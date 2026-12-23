//! Where the player ends up. The player stands at 10, 64, -5 and looks south, towards +z.

use souledit_core::trace::Sight;

use crate::Click;
use crate::testing::Server;
use crate::testing::world::{WORLD, block, put};

/// Puts a wall two blocks high.
fn wall(server: &mut Server, z: std::ops::Range<i32>) {
    for z in z {
        put(&mut server.world, [10, 64, z], "stone");
        put(&mut server.world, [10, 65, z], "stone");
    }
}

/// Where a command leads, or what it tells.
fn go(server: &Server, line: &str) -> Result<[i32; 3], String> {
    let told = server.type_line(line);
    let Some((world, to)) = server.moved.take() else {
        return Err(told.join("\n"));
    };
    assert_eq!(world, WORLD);
    Ok([to.x, to.y, to.z])
}

#[test]
fn a_wall_is_passed_to_the_first_free_place() {
    let mut server = Server::new("thru");
    assert!(go(&server, "/thru").unwrap_err().contains("no wall"));
    wall(&mut server, -3..3);
    assert_eq!(go(&server, "/thru"), Ok([10, 64, 3]));
    // One block of room is not enough, and neither is fire.
    put(&mut server.world, [10, 64, 0], "air");
    assert_eq!(go(&server, "/thru"), Ok([10, 64, 3]));
    put(&mut server.world, [10, 65, 0], "fire");
    assert_eq!(go(&server, "/thru"), Ok([10, 64, 3]));
    // Ground two blocks lower is taken, deeper it is not.
    put(&mut server.world, [10, 61, 3], "stone");
    assert_eq!(go(&server, "/thru"), Ok([10, 62, 3]));
    wall(&mut server, 3..4);
    assert!(go(&server, "/thru").unwrap_err().contains('6'));
    server.configure("navigation.max-wall = 7");
    assert_eq!(go(&server, "/thru"), Ok([10, 64, 4]));
}

#[test]
fn jumping_ends_on_top_of_the_wall_in_view() {
    let mut server = Server::new("jumpto");
    assert!(go(&server, "/jumpto").unwrap_err().contains("300"));
    wall(&mut server, 9..10);
    server.sight = Some(Sight {
        at: block([10, 64, 9]),
        before: block([10, 64, 8]),
        state: None,
        is_hit: true,
    });
    assert_eq!(go(&server, "/j"), Ok([10, 66, 9]));
    assert_eq!(server.looked.take().unwrap().0, 300);
    assert_eq!(go(&server, "/jumpto 1,~2,3"), Ok([1, 66, 3]));
    assert_eq!(go(&server, "/jumpto world,1,2,3"), Ok([1, 2, 3]));
    let wrong = go(&server, "/jumpto world,1,x,3").unwrap_err();
    assert!(wrong.contains("/jumpto world,1,x ← here"), "{wrong}");

    let click = Click {
        is_left: true,
        on: None,
    };
    server.click_as("minecraft:compass", click).unwrap();
    assert_eq!(server.moved.take().unwrap().1, block([10, 66, 9]));
    assert_eq!(server.looked.take().unwrap().0, 100);
}
