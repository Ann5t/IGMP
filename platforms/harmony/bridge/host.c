#include <napi/native_api.h>
#include <rawfile/raw_file_manager.h>
#include <pthread.h>
#include <math.h>
#include <string.h>

extern int igmp_init(const char *,size_t,int);
extern int igmp_set_window(const char *);
extern int igmp_present(int,int,float);
extern int igmp_action(int);
extern int igmp_touch(int,float,float);
extern int igmp_insets(float,float,float,float);
extern char *igmp_events(void);
extern void igmp_free(char *);
extern int igmp_delay(void);
extern void igmp_shutdown(void);

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static napi_threadsafe_function wake;
static NativeResourceManager *resources;
static size_t readers;
static bool closing;

// A one-element queue coalesces notifications. The actual state and callbacks
// stay in the Rust host. The audio write callback never enters this function.
void igmp_wake(void) {
    pthread_mutex_lock(&lock);
    if (wake) napi_call_threadsafe_function(wake, NULL, napi_tsfn_nonblocking);
    pthread_mutex_unlock(&lock);
}
RawFile *igmp_raw_open(const char *path) {
    pthread_mutex_lock(&lock);
    RawFile *file = resources && !closing ? OH_ResourceManager_OpenRawFile(resources, path) : NULL;
    if (file) readers++;
    pthread_mutex_unlock(&lock);
    return file;
}
// A cancelled artwork or preparation job may still hold its own raw file.
static void release_if_closed(void) {
    if (!closing || readers || !resources) return;
    OH_ResourceManager_ReleaseNativeResourceManager(resources);
    resources = NULL;
}
void igmp_raw_close(RawFile *file) {
    OH_ResourceManager_CloseRawFile(file);
    pthread_mutex_lock(&lock);
    readers--;
    release_if_closed();
    pthread_mutex_unlock(&lock);
}
static void cleanup(void *unused) {
    (void)unused;
    pthread_mutex_lock(&lock);
    napi_threadsafe_function previous = wake;
    wake = NULL;
    closing = true;
    pthread_mutex_unlock(&lock);
    if (previous) napi_release_threadsafe_function(previous, napi_tsfn_abort);
    igmp_shutdown();
    igmp_set_window("");
    pthread_mutex_lock(&lock);
    release_if_closed();
    pthread_mutex_unlock(&lock);
}
static napi_value number(napi_env env, int n) {
    napi_value result;
    return napi_create_int32(env, n, &result) == napi_ok ? result : NULL;
}
static napi_value setup(napi_env env, napi_callback_info info) {
    size_t count = 4, bytes = 0;
    napi_value args[4], name;
    bool chinese = true;
    char path[4097];
    if (napi_get_cb_info(env, info, &count, args, NULL, NULL) || count != 4 ||
        napi_get_value_string_utf8(env, args[0], path, sizeof path, &bytes) ||
        !bytes || bytes >= sizeof(path)-1 || strlen(path) != bytes ||
        napi_get_value_bool(env, args[2], &chinese)) return number(env, -10);
    napi_threadsafe_function fresh = NULL;
    if (napi_create_string_utf8(env, "igmp-update", NAPI_AUTO_LENGTH, &name) ||
        napi_create_threadsafe_function(env, args[3], NULL, name, 1, 1, NULL, NULL, NULL, NULL,
                                        &fresh)) return number(env, -12);
    napi_unref_threadsafe_function(env, fresh);
    pthread_mutex_lock(&lock);
    if (!resources) {
        resources = OH_ResourceManager_InitNativeResourceManager(env, args[1]);
        closing = false;
    }
    if (!resources || closing) {
        pthread_mutex_unlock(&lock);
        napi_release_threadsafe_function(fresh, napi_tsfn_abort);
        return number(env, -11);
    }
    napi_threadsafe_function previous = wake;
    wake = fresh;
    pthread_mutex_unlock(&lock);
    if (previous) napi_release_threadsafe_function(previous, napi_tsfn_abort);
    else if (napi_add_env_cleanup_hook(env, cleanup, NULL)) { cleanup(NULL); return number(env, -13); }
    return number(env, igmp_init(path, bytes, chinese));
}
static napi_value target(napi_env env, napi_callback_info info) {
    size_t count = 1, len = 0;
    char id[32];
    napi_value arg;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) || count != 1 ||
        napi_get_value_string_utf8(env, arg, id, sizeof id, &len) || len >= sizeof(id)-1)
        return number(env, -1);
    return number(env, igmp_set_window(id));
}
static int numbers(napi_env env, napi_callback_info info, double *v, size_t n) {
    napi_value args[4];
    size_t count = n;
    if (n > 4 || napi_get_cb_info(env, info, &count, args, NULL, NULL) || count != n) return 0;
    for (size_t i = 0; i < n; ++i) {
        if (napi_get_value_double(env, args[i], v + i) || !isfinite(v[i]) || fabs(v[i]) > 65536)
            return 0;
    }
    return 1;
}
static napi_value paint(napi_env env, napi_callback_info info) {
    double v[3];
    return number(env, numbers(env, info, v, 3) ? igmp_present((int)v[0], (int)v[1], (float)v[2]) : -1);
}
static napi_value touch(napi_env env, napi_callback_info info) {
    double v[3];
    return number(env, numbers(env, info, v, 3) ? igmp_touch((int)v[0], (float)v[1], (float)v[2]) : 0);
}
static napi_value insets(napi_env env, napi_callback_info info) {
    double v[4];
    return number(env, numbers(env, info, v, 4)
        ? igmp_insets((float)v[0], (float)v[1], (float)v[2], (float)v[3]) : 0);
}
static napi_value command(napi_env env, napi_callback_info info) {
    napi_value arg;
    size_t count = 1;
    int32_t code;
    if (napi_get_cb_info(env, info, &count, &arg, NULL, NULL) || count != 1 ||
        napi_get_value_int32(env, arg, &code)) return number(env, 0);
    return number(env, igmp_action(code));
}
static napi_value events(napi_env env, napi_callback_info info) {
    (void)info;
    napi_value data;
    char *text = igmp_events();
    napi_status status = napi_create_string_utf8(env, text ? text : "[]", NAPI_AUTO_LENGTH, &data);
    igmp_free(text);
    return status == napi_ok ? data : NULL;
}
static napi_value delay(napi_env env, napi_callback_info info) {
    (void)info;
    return number(env, igmp_delay());
}
static napi_value init(napi_env env, napi_value exports) {
    const napi_property_descriptor methods[] = {
        {.utf8name="setup", .method=setup}, {.utf8name="surface", .method=target},
        {.utf8name="render", .method=paint}, {.utf8name="touch", .method=touch},
        {.utf8name="command", .method=command}, {.utf8name="events", .method=events},
        {.utf8name="delay", .method=delay}, {.utf8name="insets", .method=insets},
    };
    if (napi_define_properties(env, exports, sizeof methods / sizeof methods[0], methods)) return NULL;
    return exports;
}
static napi_module module = {.nm_version=1, .nm_register_func=init, .nm_modname="igmp_harmony"};
__attribute__((constructor)) static void register_igmp(void) {
    napi_module_register(&module);
}
