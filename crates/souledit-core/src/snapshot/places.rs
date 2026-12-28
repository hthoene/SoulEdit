//! Where the chunks of a world lie in a snapshot.

/// The folders in which the chunks of a world can lie, the likeliest first. Servers have moved them
/// more than once, and a snapshot may hold the folder of the world or only what is in it.
#[derive(Clone, Debug)]
pub struct Places {
    /// With the folder of the world.
    whole: Vec<String>,
    /// The names that the folder of the world can have, with the places inside of it.
    names: Vec<(String, Vec<String>)>,
}

/// A folder of a snapshot that holds chunks.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Place {
    /// How likely it is the right one; less is better.
    rank: usize,
    length: usize,
    /// The folder that has `region` in it.
    pub chunks: String,
    /// The folder of the world around it.
    pub world: String,
}

fn join(folder: &str, inner: &str) -> String {
    match (folder, inner) {
        ("", path) | (path, "") => path.to_owned(),
        _ => format!("{folder}/{inner}"),
    }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

impl Places {
    /// Those of a world whose chunks lie in this folder now, counted from the folder of the server:
    /// `world/dimensions/minecraft/the_nether`.
    pub fn new(folder: &str) -> Self {
        let folder = folder.replace('\\', "/");
        let folder = folder.trim_matches('/');
        let (world, inner) = match folder.find("/dimensions/") {
            Some(at) => (&folder[..at], &folder[at + 1..]),
            None => (folder, ""),
        };
        let old: &[&str] = match inner {
            "dimensions/minecraft/overworld" | "" => &[""],
            "dimensions/minecraft/the_nether" => &["DIM-1"],
            "dimensions/minecraft/the_end" => &["DIM1"],
            _ => &[],
        };
        let mut names = vec![(last(world).to_owned(), inside(inner, old))];
        // Other servers give each dimension a world of its own beside the first one.
        match (inner, old) {
            (_, [""]) => {}
            (_, [old]) => {
                let own = if *old == "DIM-1" { "nether" } else { "the_end" };
                let own = format!("{}_{own}", last(world));
                names.push((own, inside(inner, &[old, ""])));
            }
            _ => {
                let own = last(inner).to_owned();
                names.push((own, inside(inner, &["", "DIM-1", "DIM1"])));
            }
        }
        let mut whole = Vec::new();
        if world.contains('/') {
            whole.push(join(world, inner));
        }
        for (name, places) in &names {
            whole.extend(places.iter().map(|place| join(name, place)));
        }
        Self { whole, names }
    }

    /// The names of the folders that hold only this world, each with its number.
    pub(super) fn own_folder(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|(known, _)| known == name)
    }

    /// The same for the name of a snapshot that begins with that of the world.
    pub(super) fn named_after(&self, name: &str) -> Option<usize> {
        let is_first = |(known, _): &(String, _)| {
            let rest = name.strip_prefix(known.as_str());
            // What follows is its time, not the rest of another name such as `world_nether`.
            let rest = rest.and_then(|rest| rest.strip_prefix(['-', '_', '.', ' ']));
            rest.is_some_and(|rest| rest.starts_with(|first: char| first.is_ascii_digit()))
        };
        self.names.iter().position(is_first)
    }

    /// All places, for a snapshot that perhaps holds only what is in the world with number `own`.
    pub(super) fn all(&self, own: Option<usize>) -> impl Iterator<Item = &str> {
        let inner = own.and_then(|own| self.names.get(own));
        let inner = inner.into_iter().flat_map(|(_, places)| places);
        self.whole.iter().chain(inner).map(String::as_str)
    }

    /// Whether a folder of an archive is one of them.
    pub(super) fn find(&self, folder: &str, own: Option<usize>) -> Option<Place> {
        let is_there = |place: &str| {
            let outside = folder.strip_suffix(place)?;
            let fits = match place {
                "" => folder.is_empty(),
                _ => outside.is_empty() || outside.ends_with('/'),
            };
            fits.then_some(())
        };
        let mut all = self.all(own).enumerate();
        let (rank, place) = all.find(|(_, place)| is_there(place).is_some())?;
        Some(Place::new(rank, folder, place))
    }
}

impl Place {
    /// The dimension whose chunks lie there. One of a world of its own counts as an overworld.
    pub fn dimension(&self) -> &'static str {
        let folder = last(&self.chunks);
        if folder == "DIM-1" || folder.ends_with("_nether") {
            "minecraft:the_nether"
        } else if folder == "DIM1" || folder.ends_with("_the_end") || folder == "the_end" {
            "minecraft:the_end"
        } else {
            "minecraft:overworld"
        }
    }

    /// `folder` ends with `place`, one of the places above.
    pub fn new(rank: usize, folder: &str, place: &str) -> Self {
        let inner = ["dimensions/", "DIM-1", "DIM1"]
            .iter()
            .filter_map(|inner| place.find(inner))
            .min()
            .unwrap_or(place.len());
        let world = &folder[..folder.len() - (place.len() - inner)];
        Self {
            rank,
            length: folder.len(),
            chunks: folder.to_owned(),
            world: world.trim_end_matches('/').to_owned(),
        }
    }
}

fn inside(inner: &str, old: &[&str]) -> Vec<String> {
    let mut places: Vec<String> = Vec::new();
    for place in std::iter::once(&inner).chain(old) {
        if !places.iter().any(|known| known == place) {
            places.push((*place).to_owned());
        }
    }
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chosen(world: &str, folders: &[&str], own: Option<usize>) -> Option<[String; 2]> {
        let places = Places::new(world);
        let found = folders.iter().filter_map(|folder| places.find(folder, own));
        found.min().map(|place| [place.chunks, place.world])
    }

    #[test]
    fn the_chunks_of_a_world_are_found_in_every_layout() {
        let nether = "world/dimensions/minecraft/the_nether";
        for (world, folder, outer) in [
            (nether, "world/dimensions/minecraft/the_nether", "world"),
            (nether, "2026-01-01/world/DIM-1", "2026-01-01/world"),
            (nether, "world_nether/DIM-1", "world_nether"),
            (
                nether,
                "world_nether/dimensions/minecraft/the_nether",
                "world_nether",
            ),
            (
                "world/dimensions/minecraft/overworld",
                "a/b/world",
                "a/b/world",
            ),
            ("world/dimensions/minecraft/plots", "plots", "plots"),
            ("world/dimensions/minecraft/plots", "plots/DIM-1", "plots"),
            ("worlds/big/dimensions/minecraft/overworld", "big", "big"),
        ] {
            let others = ["other", "other/DIM-1", "overworld", "my_world", folder];
            let found = chosen(world, &others, None);
            assert_eq!(
                found,
                Some([folder.to_owned(), outer.to_owned()]),
                "{world}"
            );
        }
    }

    #[test]
    fn one_dimension_is_never_taken_for_another() {
        let folders = ["world", "world/DIM1", "world_the_end/DIM1", "", "DIM1"];
        let nether = "world/dimensions/minecraft/the_nether";
        for own in [None, Some(0)] {
            assert_eq!(chosen(nether, &folders, own), None);
        }
        let overworld = "world/dimensions/minecraft/overworld";
        assert_eq!(chosen(overworld, &["", "DIM-1"], None), None);
        let bare = chosen(overworld, &["", "DIM-1"], Some(0));
        assert_eq!(bare, Some([String::new(), String::new()]));
        for (folders, expected) in [(&["", "DIM-1"][..], "DIM-1"), (&[""], "")] {
            let bare = chosen(nether, folders, Some(1));
            assert_eq!(bare.map(|[chunks, _]| chunks).as_deref(), Some(expected));
        }
    }
}
