//! Lists of patterns and masks that have a name or sign of their own.

use super::{ParseError, Reader};

/// A pattern or mask with a name (`#surface`) or sign (`%50`) of its own.
#[derive(Debug)]
pub struct Named<P: 'static> {
    /// What it begins with, the usual name first. One with `#` is a whole word; any other is a
    /// sign, never a letter or digit, and what follows belongs to the arguments.
    pub names: &'static [&'static str],
    /// The arguments as shown to players, `[distance][mask]`. Empty if there are none.
    pub usage: &'static str,
    /// A complete example.
    pub example: &'static str,
    /// The text key of its description, without the plugin's name.
    pub text: &'static str,
    /// Reads the arguments, from behind the name on.
    pub parse: fn(&mut Reader<'_>) -> Result<P, ParseError>,
}

/// Declares one module for each pattern or mask and lists the `NAMED` of each.
macro_rules! named {
    ($plan:ty: $($name:ident),* $(,)?) => {
        $(mod $name;)*

        /// All of them, in the order players see.
        pub const ALL: &[&crate::parse::Named<$plan>] = &[$(&$name::NAMED),*];
    };
}
pub(crate) use named;
