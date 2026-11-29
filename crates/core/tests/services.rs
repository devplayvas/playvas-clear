//! Services, on a registry made up in memory.

use std::cell::RefCell;
use std::collections::BTreeMap;

use playvas_clear_core::services::{self, AUTOMATIC, Control, ON_DEMAND};
use playvas_clear_core::startup::{Hive, Refusal, Registry, Value};

#[derive(Default)]
struct Memory(RefCell<BTreeMap<(String, String), Value>>, bool);

impl Registry for Memory {
    fn names(&self, _: Hive, _: &str) -> Vec<String> {
        Vec::new()
    }
    fn subkeys(&self, _: Hive, _: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
    fn get(&self, _: Hive, key: &str, name: &str) -> Result<Option<Value>, String> {
        Ok(self.0.borrow().get(&(key.to_string(), name.to_string())).cloned())
    }
    fn set_binary(&self, _: Hive, _: &str, _: &str, _: &[u8]) -> Result<(), String> {
        Err("never".to_string())
    }
    fn delete(&self, _: Hive, _: &str, _: &str) -> Result<(), String> {
        Err("never".to_string())
    }
}

impl Control for Memory {
    fn set_start(&self, name: &str, start: u32) -> Result<(), String> {
        if !self.1 {
            self.0.borrow_mut().insert((format!(r"Base\{name}"), "Start".to_string()), Value::Number(start));
        }
        Ok(())
    }
}

const GOOD: &str = r#""C:\Program Files (x86)\INCAInternet\nProtect Online Security\nossvc.exe" /SVC"#;

fn with(name: &str, command: &str, start: u32, kind: u32) -> Memory {
    let memory = Memory::default();
    for (value, data) in [("ImagePath", Value::Text(command.to_string())), ("Start", Value::Number(start)), ("Type", Value::Number(kind))] {
        memory.0.borrow_mut().insert((format!(r"Base\{name}"), value.to_string()), data);
    }
    memory
}

fn base() -> (Hive, String) {
    (Hive::User, "Base".to_string())
}

#[test]
fn a_known_service_is_switched_between_the_two_start_types() {
    let memory = with("nossvc", GOOD, AUTOMATIC, 0x10);
    let change = |from, to| services::replace(&memory, &base(), &memory, "nossvc", from, to);
    let listed = services::list(&memory, &base());
    assert_eq!((listed.len(), listed[0].name, listed[0].is_enabled()), (1, "nossvc", true));
    assert_eq!(change(ON_DEMAND, AUTOMATIC), Err(Refusal::Changed));
    for other in [0, 1, 4, 99] {
        assert_eq!(change(AUTOMATIC, other), Err(Refusal::UnknownRecord));
    }
    change(AUTOMATIC, ON_DEMAND).unwrap();
    assert!(!services::list(&memory, &base())[0].is_enabled());
    change(ON_DEMAND, AUTOMATIC).unwrap();
}

#[test]
fn every_other_service_is_neither_listed_nor_changed() {
    for (name, command, start, kind) in [
        ("WinDefend", r"C:\ProgramData\Defender\MsMpEng.exe", 2, 0x10),
        ("nossvc", r"C:\Windows\System32\svchost.exe -k netsvcs", 2, 0x10),
        ("nossvc", r#""C:\INCAInternet\nProtect GameGuard\nossvc.exe""#, 2, 0x10),
        ("nossvc", r#""C:\INCAInternet\..\INCAInternet\nProtect Online Security\nossvc.exe""#, 2, 0x10),
        ("nossvc", r#""C:\Temp\INCAInternet\nProtect Online Security\nossvc.exe""#, 2, 0x10),
        ("nossvc", r#""%ProgramFiles%\INCAInternet\nProtect Online Security\nossvc.exe""#, 2, 0x10),
        ("nossvc", GOOD, 0, 0x10),
        ("nossvc", GOOD, 4, 0x10),
        ("nossvc", GOOD, 2, 1),
        ("nossvc", GOOD, 2, 0x20),
    ] {
        let memory = with(name, command, start, kind);
        assert!(services::list(&memory, &base()).is_empty(), "{name} {command}");
        assert_eq!(services::replace(&memory, &base(), &memory, name, AUTOMATIC, ON_DEMAND), Err(Refusal::Missing), "{name} {command}");
    }
    // A change that does not take is told.
    let mut deaf = with("nossvc", GOOD, AUTOMATIC, 0x10);
    deaf.1 = true;
    assert!(matches!(services::replace(&deaf, &base(), &deaf, "nossvc", AUTOMATIC, ON_DEMAND), Err(Refusal::Failed(_))));
}
