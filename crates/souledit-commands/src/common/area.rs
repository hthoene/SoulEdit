//! The list of an area.

/// Declares the modules of an area and lists the `COMMAND` of each: `area! { help, version }`.
macro_rules! area {
    ($($name:ident),* $(,)?) => {
        $(mod $name;)*

        /// The commands of this area.
        pub const COMMANDS: &[&crate::Command] = &[$(&$name::COMMAND),*];
    };
}
pub(crate) use area;
