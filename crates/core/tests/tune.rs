//! Changing settings, on settings made up in memory. The real ones are only read.

use std::cell::RefCell;

use playvas_clear_core::tune::{self, BALANCED, Change, HIGH_PERFORMANCE, ITEMS, Item, Refusal, Setting, System};

struct Memory {
    values: RefCell<Vec<(Item, Setting)>>,
    plans: Vec<u128>,
    /// Accepts a change without making it.
    deaf: bool,
    silent: bool,
    /// Number of changes that are refused.
    refuse: std::cell::Cell<usize>,
}

impl Memory {
    fn new() -> Memory {
        Memory {
            values: RefCell::new(ITEMS.into_iter().map(|item| (item, if item == Item::PowerPlan { Setting::Plan(7) } else { Setting::On(true) })).collect()),
            plans: vec![7, BALANCED, HIGH_PERFORMANCE],
            deaf: false,
            silent: false,
            refuse: Default::default(),
        }
    }
}

impl System for Memory {
    fn get(&self, item: Item) -> Result<Setting, String> {
        if self.silent {
            return Err("unreadable".to_string());
        }
        Ok(self.values.borrow().iter().find(|(of, _)| *of == item).unwrap().1)
    }
    fn set(&self, item: Item, setting: Setting) -> Result<(), String> {
        if self.refuse.get() > 0 {
            self.refuse.set(self.refuse.get() - 1);
            return Err("refused".to_string());
        }
        if !self.deaf {
            self.values.borrow_mut().iter_mut().find(|(of, _)| *of == item).unwrap().1 = setting;
        }
        Ok(())
    }
    fn plans(&self) -> Vec<u128> {
        self.plans.clone()
    }
}

#[test]
fn settings_are_changed_and_taken_back_exactly() {
    let memory = Memory::new();
    for (item, after) in [(Item::WindowAnimation, Setting::On(false)), (Item::ControlAnimation, Setting::On(false)), (Item::DragContents, Setting::On(false)), (Item::PowerPlan, Setting::Plan(HIGH_PERFORMANCE))] {
        let before = memory.get(item).unwrap();
        let change = tune::set(&memory, item, after).unwrap().unwrap();
        assert_eq!(change, Change { item, before, after });
        assert_eq!(memory.get(item), Ok(after));
        assert_eq!(tune::set(&memory, item, after), Ok(None));
        tune::restore(&memory, &change).unwrap();
        // Also a plan that is not one of the two.
        assert_eq!(memory.get(item), Ok(before));
        // Taken back already.
        assert_eq!(tune::restore(&memory, &change), Err(Refusal::Changed));
    }
}

#[test]
fn unsuitable_values_and_failures_change_nothing() {
    let memory = Memory::new();
    for (item, value) in [(Item::PowerPlan, Setting::Plan(7)), (Item::PowerPlan, Setting::On(true)), (Item::WindowAnimation, Setting::Plan(BALANCED))] {
        assert_eq!(tune::set(&memory, item, value), Err(Refusal::Unsuitable));
    }
    let without = Memory { plans: vec![BALANCED], ..Memory::new() };
    assert_eq!(tune::set(&without, Item::PowerPlan, Setting::Plan(HIGH_PERFORMANCE)), Err(Refusal::Unsuitable));
    let deaf = Memory { deaf: true, ..Memory::new() };
    assert!(matches!(tune::set(&deaf, Item::DragContents, Setting::On(false)), Err(Refusal::Failed(_))));
    let silent = Memory { silent: true, ..Memory::new() };
    assert!(matches!(tune::set(&silent, Item::DragContents, Setting::On(false)), Err(Refusal::Failed(_))));
    assert_eq!(Item::named("registry"), None);
    assert_eq!(tune::Page::named("cmd.exe"), None);
    assert!(ITEMS.into_iter().all(|item| Item::named(item.key()) == Some(item)));
}

#[test]
fn one_change_of_each_setting_is_remembered_and_taken_back() {
    use playvas_clear_core::undo::remember;

    let item = Item::WindowAnimation;
    let memory = Memory::new();
    let mut changes = Vec::new();
    let change = |changes: &mut Vec<Change>, item, to| {
        if let Some(change) = tune::set(&memory, item, to).unwrap() {
            remember(changes, change);
        }
    };
    // Back where it was: nothing to take back.
    change(&mut changes, item, Setting::On(false));
    change(&mut changes, item, Setting::On(true));
    assert!(changes.is_empty());
    // Changed by something else after that: left alone.
    memory.set(item, Setting::On(false)).unwrap();
    let outcome = tune::restore_all(&memory, changes.clone());
    assert_eq!((outcome.restored, outcome.given_up, memory.get(item)), (0, 0, Ok(Setting::On(false))));

    // Something else in between: gone back to what it chose, not before it.
    change(&mut changes, Item::PowerPlan, Setting::Plan(BALANCED));
    memory.set(Item::PowerPlan, Setting::Plan(99)).unwrap();
    change(&mut changes, Item::PowerPlan, Setting::Plan(HIGH_PERFORMANCE));
    assert_eq!(changes.len(), 1);
    // Refused at first: kept, and done the next time.
    memory.refuse.set(1);
    let outcome = tune::restore_all(&memory, changes);
    assert_eq!((outcome.restored, outcome.given_up, outcome.left.len()), (0, 0, 1));
    // Taken back by a try that could not be looked at counts as done.
    let again = outcome.left.clone();
    assert_eq!(tune::restore_all(&memory, outcome.left).restored, 1);
    assert_eq!(memory.get(Item::PowerPlan), Ok(Setting::Plan(99)));
    assert_eq!(tune::restore_all(&memory, again.clone()).restored, 1);
    // Changed by something else since: given up and left alone.
    memory.set(Item::PowerPlan, Setting::Plan(5)).unwrap();
    assert_eq!(tune::restore_all(&memory, again.clone()).given_up, 1);
    assert_eq!(memory.get(Item::PowerPlan), Ok(Setting::Plan(5)));
    // Not readable: kept.
    let silent = Memory { silent: true, ..Memory::new() };
    assert_eq!(tune::restore_all(&silent, again).left.len(), 1);
}

#[cfg(windows)]
#[test]
fn the_real_settings_can_be_read() {
    use playvas_clear_core::tune::WindowsSystem;

    for item in ITEMS {
        let first = WindowsSystem.get(item).unwrap();
        assert_eq!(WindowsSystem.get(item).unwrap(), first);
        assert_eq!(matches!(first, Setting::Plan(_)), item == Item::PowerPlan);
    }
    let Setting::Plan(plan) = WindowsSystem.get(Item::PowerPlan).unwrap() else { panic!() };
    assert!(WindowsSystem.plans().contains(&plan));
}
