//! Where the player ends up. The player stands at 10, 64, -5 and looks south, towards +z.

use souledit_core::trace::Sight;

use crate::Click;
use crate::testing::Server;
use crate::testing::world::{WORLD, at, block, carry_out, put};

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

/// Puts one block after another above and below the player.
fn column(server: &mut Server, heights: &[i32], state: &str) {
    for &y in heights {
        put(&mut server.world, [10, y, -5], state);
    }
}

#[test]
fn floors_are_counted_up_and_down() {
    let mut server = Server::new("floors");
    assert!(
        go(&server, "/ascend")
            .unwrap_err()
            .contains("no floor above")
    );
    assert!(go(&server, "/desc").unwrap_err().contains("no floor below"));
    // Between 70 and 72 there is no room for a player. The slab at the feet is no floor.
    column(&mut server, &[50, 55, 63, 64, 67, 70, 72, 319], "stone");
    assert_eq!(go(&server, "/asc"), Ok([10, 68, -5]));
    assert_eq!(server.type_line("/ascend 2"), ["Floors up: 2."]);
    assert_eq!(server.moved.take().unwrap().1, block([10, 73, -5]));
    assert_eq!(server.type_line("/ascend 9"), ["Floors up: 3."]);
    assert_eq!(server.moved.take().unwrap().1, block([10, 320, -5]));
    assert_eq!(go(&server, "/descend"), Ok([10, 56, -5]));
    assert_eq!(server.type_line("/descend 5"), ["Floors down: 2."]);
    assert_eq!(server.moved.take().unwrap().1, block([10, 51, -5]));
}

#[test]
fn only_who_is_stuck_gets_out() {
    let mut server = Server::new("unstuck");
    assert!(go(&server, "/unstuck").unwrap_err().contains("not stuck"));
    column(&mut server, &[65, 67], "stone");
    assert_eq!(go(&server, "/!"), Ok([10, 68, -5]));
    column(&mut server, &[65], "fire");
    assert_eq!(go(&server, "/unstuck"), Ok([10, 68, -5]));
}

#[test]
fn glass_or_flight_keeps_who_went_up() {
    let mut server = Server::new("up");
    // The glass is an edit; the player follows it.
    let glass = |server: &Server, line: &str| {
        assert_eq!(server.type_line(line), [""; 0]);
        let mut edit = server.edits.borrow_mut().pop().unwrap();
        assert!(edit.recording.is_some());
        let there = edit.then.take().unwrap();
        let mut world = server.world.clone();
        carry_out(edit, &mut world);
        let to = [there.to.x, there.to.y, there.to.z];
        assert_eq!(at(&world, [to[0], to[1] - 1, to[2]]), "glass");
        assert!(!there.flies && server.moved.take().is_none());
        to
    };
    assert_eq!(glass(&server, "/up 5"), [10, 69, -5]);
    assert_eq!(glass(&server, "/up 4000"), [10, 320, -5]);
    assert_eq!(glass(&server, "/up 5 -f"), [10, 69, -5]);
    assert!(go(&server, "/ceil").unwrap_err().contains("no ceiling"));
    server.may_fly = true;
    assert_eq!(glass(&server, "/up 5 -fg"), [10, 69, -5]);
    assert_eq!(go(&server, "/up 5 -f"), Ok([10, 69, -5]));
    assert!(server.flies.get());

    column(&mut server, &[74], "stone");
    assert_eq!(glass(&server, "/ceil"), [10, 72, -5]);
    assert_eq!(glass(&server, "/up 8"), [10, 72, -5]);
    for line in ["/up 9", "/up 20", "/up 4000"] {
        assert!(go(&server, line).unwrap_err().contains("in the way"));
    }
    assert_eq!(glass(&server, "/ceil 7"), [10, 65, -5]);
    assert!(go(&server, "/ceil 8").unwrap_err().contains("too low"));
    server.configure("navigation.hold = \"flight\"");
    assert_eq!(go(&server, "/ceil 2"), Ok([10, 70, -5]));
    assert!(server.flies.get());
    assert_eq!(glass(&server, "/ceil 2 -g"), [10, 70, -5]);

    // Nothing is needed on solid ground, and only air makes room for glass.
    column(&mut server, &[64], "stone");
    column(&mut server, &[66], "water");
    assert_eq!(go(&server, "/up 1 -g"), Ok([10, 65, -5]));
    assert!(!server.flies.get());
    assert_eq!(go(&server, "/up 3 -g"), Ok([10, 67, -5]));
    column(&mut server, &[66], "stone");
    assert!(go(&server, "/up 1").unwrap_err().contains("in the way"));
}
