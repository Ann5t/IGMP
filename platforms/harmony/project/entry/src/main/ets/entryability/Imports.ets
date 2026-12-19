import { common } from '@kit.AbilityKit';
import { fileIo as fs, fileUri, picker } from '@kit.CoreFileKit';

// Restrict the destination to the current library's explicit import directory.
// Only files the user picked can be copied. No broad storage permission.
export async function chooseFiles(ctx: common.UIAbilityContext, folder: string, zh: boolean): Promise<string> {
  const root = ctx.filesDir + '/libraries/';
  if (!folder.startsWith(root) || !/^[0-9a-f]{64}\/imports\/[a-z0-9_-]+$/.test(folder.slice(root.length))) {
    throw new Error('invalid library');
  }
  const dlg = new picker.DocumentViewPicker(ctx);
  const selected = await dlg.select({maxSelectNumber: 256});
  if (!selected.length) { return ''; }
  let copied = 0;
  let failed = 0;
  for (const uri of selected) {
    let name = '';
    try { name = new fileUri.FileUri(uri).name; } catch (_) { failed++; continue; }
    if (!/^[^.\u0000-\u001f/\\][^\u0000-\u001f/\\]{0,120}\.(pcm|ogg|wav|mp3|flac)$/i.test(name)) {
      failed++;
      continue;
    }
    const tmp = folder + '/.' + name + '.part';
    try {
      const file = await fs.open(uri, fs.OpenMode.READ_ONLY);
      try {
        const meta = await fs.stat(file.fd);
        const pcm = name.toLowerCase().endsWith('.pcm');
        if (!meta.isFile() || meta.size < 1 || meta.size > (pcm ? 24 : 256) * 1024 * 1024 ||
          (pcm && meta.size % 2 !== 0)) { throw new Error('invalid size'); }
        await fs.copyFile(file.fd, tmp);
        if ((await fs.stat(tmp)).size !== meta.size) { throw new Error('partial copy'); }
        await fs.rename(tmp, folder + '/' + name);
        copied++;
      } finally { await fs.close(file); }
    } catch (_) {
      failed++;
      try { await fs.unlink(tmp); } catch (_) { /* no temporary file */ }
    }
  }
  if (zh) {
    return '已复制 ' + copied + ' 个文件' + (failed ? '，跳过 ' + failed + ' 个' : '') +
      (copied ? '。停止后重新播放该声景生效。' : '，请选择可用的音频文件。');
  }
  return 'Copied ' + copied + ', skipped ' + failed + '. ' +
    (copied ? 'Stop and reopen the soundscape.' : 'Select a supported file.');
}
