//! A fresh, import-free interpreter per active pack. Never run in an audio callback.
use crate::{Error, Result};
use igmp_protocol::{Input, MAX_MESSAGE, Plan};
use wasmi::{
    Config, EnforcedLimits, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

pub const MAX_MODULE: usize = 2 * 1024 * 1024;
const FUEL: u64 = 16_000_000;
pub struct Guest {
    store: Store<StoreLimits>,
    memory: Memory,
    input: TypedFunc<u32, u32>,
    step: TypedFunc<(), u64>,
    bytes: Vec<u8>,
    failed: bool,
}

impl Guest {
    pub fn new(wasm: &[u8]) -> Result<Self> {
        if wasm.len() > MAX_MODULE {
            return Err(Error::Budget);
        }
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .wasm_multi_memory(false)
            .ignore_custom_sections(true)
            .set_max_stack_height(128 * 1024)
            .enforced_limits(EnforcedLimits::strict());
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|_| Error::Invalid("wasm module"))?;
        if module.imports().next().is_some() {
            return Err(Error::Invalid("module imports"));
        }
        let mut store = Store::new(
            &engine,
            StoreLimitsBuilder::new()
                .memory_size(8 * 1024 * 1024)
                .memories(1)
                .tables(1)
                .instances(1)
                .table_elements(2048)
                .trap_on_grow_failure(true)
                .build(),
        );
        store.limiter(|limits| limits);
        store.set_fuel(FUEL).map_err(|_| Error::Guest)?;
        let instance = Linker::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .map_err(|_| Error::Guest)?;
        Ok(Self {
            input: instance
                .get_typed_func(&store, "igmp_input")
                .map_err(|_| Error::Incompatible)?,
            step: instance
                .get_typed_func(&store, "igmp_step")
                .map_err(|_| Error::Incompatible)?,
            memory: instance
                .get_memory(&store, "memory")
                .ok_or(Error::Incompatible)?,
            store,
            bytes: Vec::new(),
            failed: false,
        })
    }

    pub fn send(&mut self, event: &Input) -> Result<Plan> {
        if self.failed {
            return Err(Error::Guest);
        }
        // A trap can leave the guest state inconsistent. Never re-enter it.
        self.failed = true;
        self.bytes.clear();
        serde_json::to_writer(&mut self.bytes, event)?;
        if self.bytes.len() > MAX_MESSAGE {
            return Err(Error::Budget);
        }
        self.store.set_fuel(FUEL).map_err(|_| Error::Guest)?;
        let address = self
            .input
            .call(&mut self.store, self.bytes.len() as u32)
            .map_err(|_| Error::Guest)?;
        self.memory
            .write(&mut self.store, address as usize, &self.bytes)
            .map_err(|_| Error::Guest)?;
        let span = self
            .step
            .call(&mut self.store, ())
            .map_err(|_| Error::Guest)?;
        let len = (span as u32) as usize;
        if len == 0 || len > MAX_MESSAGE {
            return Err(Error::Budget);
        }
        self.bytes.resize(len, 0);
        self.memory
            .read(&self.store, (span >> 32) as usize, &mut self.bytes)
            .map_err(|_| Error::Guest)?;
        let reply = serde_json::from_slice(&self.bytes)?;
        self.failed = false;
        Ok(reply)
    }

    pub fn fuel_used(&self) -> u64 {
        FUEL.saturating_sub(self.store.get_fuel().unwrap_or_default())
    }
    pub fn memory_bytes(&self) -> usize {
        self.memory.data(&self.store).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use igmp_protocol::Event;

    fn module(body: &str) -> Vec<u8> {
        wat::parse_str(format!(
            r#"(module (memory (export "memory") 1)
        (func (export "igmp_input") (param i32) (result i32) i32.const 12)
        (func (export "igmp_step") (result i64) {body}))"#
        ))
        .unwrap()
    }

    #[test]
    fn rejects_imports_and_oversized_guests() {
        let body = wat::parse_str(r#"(module (import "env" "fs" (func)))"#).unwrap();
        assert!(matches!(
            Guest::new(&body),
            Err(Error::Invalid("module imports"))
        ));
        assert!(matches!(
            Guest::new(&vec![0; MAX_MODULE + 1]),
            Err(Error::Budget)
        ));
    }
    #[test]
    fn bounds_start_function_and_memory() {
        for source in [
            "(module (memory 129))",
            "(module (func $main (loop br 0)) (start $main))",
        ] {
            assert!(matches!(
                Guest::new(&wat::parse_str(source).unwrap()),
                Err(Error::Guest)
            ));
        }
    }
    #[test]
    fn rejects_bad_messages_overruns_and_spins() {
        let event = Input {
            now_ms: 0,
            frame: 0,
            rate: 24000,
            event: Event::Wake,
        };
        for body in [
            "i64.const 4000000",
            "i64.const 0xfffffff000000010",
            "i32.const 200 memory.grow drop i64.const 0",
            "loop br 0 end i64.const 0",
            "i64.const 24",
            "unreachable",
        ] {
            let mut guest = Guest::new(&module(body)).unwrap();
            assert!(guest.send(&event).is_err());
            assert!(matches!(guest.send(&event), Err(Error::Guest)));
        }
    }
}
