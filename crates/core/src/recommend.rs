//! Programs that can be removed without losing anything: what needs them
//! installs them again. Only products that were looked at are listed, each
//! by the beginning of the name it registers.

use crate::programs::Program;

/// What a listed program is there for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    /// Signing in and signing with a certificate.
    Certificate,
    /// Protecting what is typed.
    Keyboard,
    /// Telling a bank about the computer.
    Device,
    /// Installing the others.
    Installer,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Item {
    /// Beginning of the registered name, in lower case.
    name: &'static str,
    /// How the product names itself.
    pub label: &'static str,
    pub purpose: Purpose,
    /// File names of its processes, as far as they were seen.
    pub processes: &'static [&'static str],
}

const ITEMS: [Item; 6] = [
    Item { name: "anysign4pc", label: "AnySign4PC", purpose: Purpose::Certificate, processes: &["AnySign4PC.exe", "AnySign4PCLauncher.exe"] },
    Item { name: "스마트공동인증", label: "스마트공동인증", purpose: Purpose::Certificate, processes: &["SmartCert.exe"] },
    Item { name: "nprotect online security", label: "nProtect Online Security", purpose: Purpose::Keyboard, processes: &["nossvc.exe"] },
    Item { name: "touchen nxkey", label: "TouchEn nxKey", purpose: Purpose::Keyboard, processes: &[] },
    Item { name: "ipinside lws", label: "IPinside LWS", purpose: Purpose::Device, processes: &[] },
    Item { name: "veraport", label: "Veraport", purpose: Purpose::Installer, processes: &[] },
];

/// The products that are looked for.
pub fn catalog() -> &'static [Item] {
    &ITEMS
}

/// The listed product the program is, if it is one.
pub fn item_of(program: &Program) -> Option<&'static Item> {
    let name = program.name.trim().to_lowercase();
    ITEMS.iter().find(|item| {
        // A whole word: what follows must not go on with the name.
        name.strip_prefix(item.name).is_some_and(|rest| !rest.starts_with(|letter: char| letter.is_alphabetic()))
    })
}
