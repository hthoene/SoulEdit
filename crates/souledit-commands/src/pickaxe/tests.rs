//! What the super pickaxe breaks.

use souledit_core::common::state::Direction;

use crate::Click;
use crate::testing::Server;
use crate::testing::world::{at, block, carry_out, put};

const PICKAXE: &str = "minecraft:iron_pickaxe";

/// Breaks at 0, 0, 0 and answers whether items drop; `None` if the game handles the click.
fn strike(server: &mut Server) -> Option<bool> {
    let click = Click {
        is_left: true,
        on: Some((block([0, 0, 0]), Direction::Up)),
    };
    server.click_as(PICKAXE, click)?;
    let edit = server.edits.borrow_mut().pop()?;
    let drops = edit.drops;
    carry_out(edit, &mut server.world);
    Some(drops)
}

/// A bent row of stone with a gap, and a block of dirt.
fn blocks(server: &mut Server) {
    for x in [0, 1, 2, 4] {
        put(&mut server.world, [x, 0, 0], "stone");
    }
    put(&mut server.world, [0, 1, 0], "dirt");
}

fn left(server: &Server) -> Vec<i32> {
    let is_there = |x: &i32| at(&server.world, [*x, 0, 0]) == "stone";
    (0..5).filter(is_there).collect()
}

#[test]
fn each_way_breaks_its_blocks() {
    let mut server = Server::new("pickaxe-ways");
    blocks(&mut server);
    assert_eq!(strike(&mut server), None);
    assert!(server.type_line("//")[0].contains("is on"));
    assert_eq!(strike(&mut server), Some(true));
    assert_eq!(left(&server), [1, 2, 4]);

    server.configure("superpickaxe.drops-many = false");
    blocks(&mut server);
    server.type_line("/sp area 4");
    assert_eq!(strike(&mut server), Some(false));
    assert_eq!(left(&server), [0; 0]);

    blocks(&mut server);
    server.type_line("/superpickaxe recur 5");
    strike(&mut server);
    assert_eq!(left(&server), [4]);
    assert_eq!(at(&server.world, [0, 1, 0]), "dirt");

    assert!(server.type_line("/sp area 6")[0].contains('5'));
    assert!(server.type_line("/, off")[0].contains("is off"));
    assert_eq!(strike(&mut server), None);
}

#[test]
fn a_way_needs_its_permission_at_every_click() {
    let mut server = Server::new("pickaxe-permission");
    blocks(&mut server);
    server.type_line("/sp recursive 2");
    server.denied.push("souledit.superpickaxe.recursive");
    assert_eq!(strike(&mut server), None);
    server.type_line("/sp single");
    assert_eq!(strike(&mut server), Some(true));
}
