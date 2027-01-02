"""What is tried and measured on a real server: checks for `server.py test`, runs and targets for
`bench.py`. The scenarios T1 to T10 and their reasons: docs/architecture.md, section 9.

A new scenario is a function below and its line in CHECKS or RUNS; its targets go into TARGETS. What
has no feature yet is in OPEN, a check that needs a fix in Soulshale in WAITING.
"""

import json
import random
import re
import shutil
import time
import tomllib
from functools import partial
from threading import Thread

import old_files
from project import ID, ROOT

NAME = tomllib.loads((ROOT / "package/plugin.toml").read_text())["name"]

# Checks: they get a server that runs and the folder of the player's program.

# Where a player at HOME looks who looks down by 30 degrees to the south.
HOME = (0.5, -60, 0.5)
AIM = (0, -61, 3)
CHANGED = r"([\d,]+) blocks? changed in ([\d.]+) s"


def run(server, line, seconds=900):
    """Has the console run an edit and gives its last message."""
    answer = server.ask(line, rf"{CHANGED}|edit has stopped", seconds)
    assert "edit has stopped" not in answer, answer
    return answer


def share(values, part):
    """The value that this part of the sorted values does not exceed."""
    return values[min(len(values) - 1, int(len(values) * part))]


def expect(server, at, block, seconds=5):
    """Fails unless the block is there soon."""
    until = time.monotonic() + seconds
    while not server.is_block(at, block):
        assert time.monotonic() < until, f"no {block} at {at}"


def stays(server, at, block):
    """Fails if the block changes within half a second."""
    time.sleep(0.5)
    assert server.is_block(at, block), f"{block} at {at} is gone"


def each_done(player, *lines):
    """Has a player run commands, each once SoulEdit has told what came of the one before."""
    for line in lines:
        start = len(player.heard)
        player.slowly(line)
        until = time.monotonic() + 30
        while not any(words[:2] == ["chat", "SoulEdit"] for _, words in player.heard[start:]):
            assert time.monotonic() < until, f"no answer to {line}"
            time.sleep(0.02)


def hears(player, start, part, seconds=20):
    """Waits until the player reads this. What they were told before can still come after `start`."""
    until = time.monotonic() + seconds
    while part not in (told := " ".join(" ".join(words) for _, words in player.heard[start:])):
        assert time.monotonic() < until, f"no {part!r} in {told}"
        time.sleep(0.02)


def builder(server, tester, **options):
    """A player at HOME with a stick in the hand who looks at AIM."""
    player = server.join(tester, **options)
    server.say(f"gamemode creative {player.name}")
    player.go(*HOME)
    player.give("hotbar.0", "stick")
    player.do("slot 0", "look 0 30")
    return player


def edit_from_console(server, _):
    server.ask("forceload add 32 32 63 63", "force load")
    for line in ("//world overworld", "//pos1 32,-60,32", "//pos2 63,-40,63"):
        server.say(line)
    corner = (63, -40, 63)
    for command, block in (("//set stone", "stone"), ("//undo", "air"), ("//redo", "stone")):
        count = run(server, command)
        assert "21,504 " in count, count
        expect(server, corner, block)
    run(server, "//replace stone 50%gold_block,50%dirt")
    assert not server.is_block(corner, "stone"), "stone is left"


def status(server, _):
    """What /souledit status tells while an edit runs and afterwards."""
    server.ask("forceload add 512 512 767 767", "force load")
    for line in ("//world overworld", "//pos1 512,-60,512", "//pos2 767,250,767", "//set 50%stone,50%dirt"):
        server.say(line)

    def tells(*told):
        """Asks until all of it is in one answer."""
        until = time.monotonic() + 60
        while True:
            start = len(server.lines)
            server.ask("souledit status", "Server: ")
            answer = "\n".join(server.lines[start:])
            if all(re.search(part, answer) for part in told):
                return
            assert time.monotonic() < until, f"{told} is not told but {answer}"

    line = r"Console in minecraft:overworld: [1-9]\d* %, [1-9][\d,]+ blocks in \d+ s"
    tells("Edits: 1 running, 0 waiting", line, r"Speed: [1-9][\d,]+ blocks per second")
    server.say("//cancel")
    tells("No edit is running")
    run(server, "//undo")


def brushes(server, tester):
    player = builder(server, tester)
    player.slowly("/brush sphere gold_block 2", "use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    player.slowly("/mask dirt", "use main")
    expect(server, (0, -62, 3), "gold_block")
    stays(server, AIM, "grass_block")
    player.slowly("/mask", "/brush cylinder glass 2 3", "use main")
    expect(server, AIM, "glass")
    player.slowly("/undo", "/undo")
    expect(server, (0, -62, 3), "dirt")
    # A lonely block on flat ground is what smoothing removes.
    server.ask("setblock 0 -60 3 stone", "Changed")
    player.slowly("/brush smooth 3 2", "look 0 20", "use main")
    expect(server, (0, -60, 3), "air")
    player.slowly("/undo", "/brush none", "look 0 30", "use main")
    expect(server, (0, -60, 3), "stone")
    server.ask("setblock 0 -60 3 air", "Changed")
    stays(server, AIM, "grass_block")
    player.leave()


def off_hand(server, tester):
    player = builder(server, tester, name="Lefty")
    player.give("weapon.offhand", "stone")
    player.slowly("/brush sphere gold_block 1")
    # The brush in the main hand takes the whole click: nothing is placed, no second edit.
    player.slowly("click off 2 -1 0")
    stays(server, (2, -60, 0), "air")
    stays(server, AIM, "grass_block")
    player.slowly("click main 2 -1 0", "click off 2 -1 0")
    expect(server, AIM, "gold_block")
    stays(server, (2, -60, 0), "air")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    # The brush of the other hand works while the main hand is empty, once per click, wherever that ends.
    player.give("weapon.offhand", "stick")
    player.give("hotbar.0", "air")
    player.slowly("use main", "use off")
    expect(server, AIM, "gold_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    player.slowly("/mask -h gold_block", "use off")
    stays(server, AIM, "grass_block")
    player.slowly("/mask -h")
    player.do("click main 0 -1 3", "click off 0 -1 3", "use off")
    expect(server, AIM, "gold_block")
    # A second edit would still be there after one undo.
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    stays(server, AIM, "grass_block")
    # Things that have a click of their own: a block, the wand.
    for item in ("stone", "wooden_axe"):
        player.give("hotbar.0", item)
        player.slowly("use main", "use off")
        stays(server, AIM, "grass_block")
    player.give("hotbar.0", "feather")
    player.slowly("/targetoffset 2 -h", "use main", "use off")
    expect(server, (0, -58, 3), "gold_block")
    stays(server, AIM, "grass_block")
    player.slowly("/undo", "/targetoffset -h")
    expect(server, (0, -58, 3), "air")
    # The wheel changes the brush, and the hand stays where it is.
    player.slowly("/scroll size -h", "slot 1", "use off")
    expect(server, (0, -61, 5), "gold_block")
    player.slowly("/undo", "/brush none -h", "use off")
    stays(server, AIM, "grass_block")
    player.leave()


def chosen_schematics(server, tester):
    """The mouse wheel goes through a folder of schematics, and a brush saved for everybody."""
    player = builder(server, tester, name="Chooser")
    kinds = ("gold_block", "glass")
    for kind in kinds:
        server.ask(f"setblock 6 -60 0 {kind}", "Changed")
        player.slowly("//pos1 6,-60,0", "//pos2 6,-60,0", "//copy")
        player.slowly(f"/schem save wheel/{kind}")
        time.sleep(1)
        server.ask("setblock 6 -60 0 air", "Changed")
    above = (0, -60, 3)
    player.slowly("/brush clipboard", "/scroll clipboard wheel")
    time.sleep(1)
    # In the order of their names: glass, then gold.
    for kind in reversed(kinds):
        player.slowly("slot 1", "use main")
        expect(server, above, kind)
        player.slowly("/undo")
        expect(server, above, "air")
    player.slowly("/brush sphere glass 1", "/savebrush -g everybody", "/brush none")
    time.sleep(0.5)
    player.leave()
    player = builder(server, tester, name="Another")
    player.slowly("/loadbrush everybody", "use main")
    expect(server, AIM, "glass")
    player.slowly("/undo", "/deletebrush everybody -g")
    expect(server, AIM, "grass_block")
    player.leave()


def without_rights(server, tester):
    player = builder(server, tester, name="Guest")
    player.slowly("/brush sphere gold_block 1", "use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    server.ask(f"deop {player.name}", "no longer")
    # The brush is still bound, but every click asks for the right.
    player.slowly("use main")
    stays(server, AIM, "grass_block")
    player.slowly("/brush sphere dirt 1", "use main", "//set stone")
    stays(server, AIM, "grass_block")
    player.leave()


def limit_groups(server, tester):
    """A stricter and a more generous group of a player who is no operator."""
    config = next(server.folder.glob("plugins/**/souledit/config.toml"))
    before = config.read_text()
    groups = "[limits.newbie]\nmax-changes = 500\n[limits.trusted]\nmax-changes = 1500\nmax-radius = 7\n"
    config.write_text(f"{before}\n{groups}")
    server.ask("souledit reload", "up to date|again|read")
    player = server.join(tester, name="Novice", op=False)
    server.ask("forceload add 176 176 191 191", "force load")

    def grant(node):
        server.ask(f"probe grant Novice souledit.{node}", "granted")

    def stones(line):
        """How many blocks an edit of 16 x 16 x 10 blocks has changed."""
        each_done(player, "//pos1 176,-50,176", "//pos2 191,-41,191", line)
        told = server.ask("//count stone", r"([\d,]+) of 2,560")
        each_done(player, "//undo")
        return int(re.search(r"([\d,]+) of 2,560", told)[1].replace(",", ""))

    for line in ("//world overworld", "//pos1 176,-50,176", "//pos2 191,-41,191"):
        server.say(line)
    for node in ("selection.pos", "region.set", "history.undo", "limits"):
        grant(node)
    for group, name, most in ((None, "default", 2560), ("newbie", "newbie", 500), ("trusted", "newbie, trusted", 1500)):
        if group:
            grant(f"limit.{group}")
        server.ask("//limits Novice", name)
        assert (found := stones("//set stone")) == most, f"{name}: {found} blocks"
    player.leave()
    config.write_text(before)
    server.ask("souledit reload", "up to date|again|read")


def content(server, at):
    """The items of a chest as the server shows them."""
    x, y, z = at
    return server.ask(f"data get block {x} {y} {z} Items", "block data|no block entity|No elements")


def chests(server, tester):
    """A chest with 27 different stacks, copied, turned, pasted and cut."""
    player = builder(server, tester, name="Keeper")
    source, copy = (4, -60, 0), (0, -60, 4)
    server.ask("setblock 4 -60 0 chest[facing=north]", "Changed")
    for slot in range(27):
        item = f"diamond_sword[custom_name='No {slot}',damage={slot}]" if slot % 2 else "stone"
        server.ask(f"item replace block 4 -60 0 container.{slot} with {item}", "Replaced")
    full = content(server, source).split("data: ")[1]
    assert full.count("Slot:") == 27, full
    player.slowly("//pos1 4,-60,0", "//pos2 4,-60,0", "//copy", "//rotate 90", "//paste")
    expect(server, copy, "chest[facing=east]")
    assert content(server, copy).endswith(full), "the pasted chest has other items"
    player.slowly("//undo")
    expect(server, copy, "air")
    player.slowly("//cut")
    expect(server, source, "air")
    player.slowly("//undo")
    expect(server, source, "chest[facing=north]")
    assert content(server, source).endswith(full), "undo brought back other items"
    server.ask("setblock 4 -60 0 air", "Changed")
    player.leave()


def container_vehicles(server, tester):
    """Vehicles with a container that are cut, pasted and moved: what is in them is there once, always."""
    player = builder(server, tester, name="Driver")
    # What other checks have dropped.
    server.say("kill @e[type=item]")
    for kind in ("chest_minecart", "hopper_minecart", "oak_chest_boat"):
        container_vehicle(server, player, kind)
    player.leave()


def container_vehicle(server, player, kind):
    kinds = f"type={kind},x=-20,y=-64,z=-20,dx=40,dy=40,dz=40"

    def holds(expected):
        """Fails unless there are so many vehicles soon, all of them full, and no item lies around."""
        until = time.monotonic() + 5
        vehicles = f"execute store result storage t n int 1 if entity @e[{kinds},nbt={{Items:[{{count:63}}]}}]"
        while True:
            server.say(vehicles)
            told = server.ask("data get storage t n", "contents: ")
            if told.endswith(f": {expected}"):
                break
            assert time.monotonic() < until, f"{kind}: {told}, not {expected}"
        server.ask("execute unless entity @e[type=item]", "Test passed")

    server.say(f'summon {kind} 4.5 -60 0.5 {{Items:[{{Slot:3b,id:"minecraft:diamond",count:63}}]}}')
    holds(1)
    each_done(player, "//pos1 4,-60,0", "//pos2 4,-59,0", "//cut -e")
    holds(0)
    each_done(player, "//undo")
    holds(1)
    each_done(player, "//redo", "//paste -oe")
    holds(1)
    each_done(player, "//paste -oe")
    holds(2)
    # One that is still to come would come back after the last is killed.
    for line in ("//undo", "//move 3 up -e", "//undo", "//redo", "//undo"):
        each_done(player, line)
        holds(1)
    server.say(f"kill @e[{kinds}]")
    server.say("kill @e[type=item]")


def clipboard_brush(server, tester):
    player = builder(server, tester, name="Stamp")
    server.ask("setblock 4 -60 0 gold_block", "Changed")
    server.ask("setblock 4 -59 0 diamond_block", "Changed")
    player.slowly("//pos1 4,-60,0", "//pos2 4,-59,0", "//copy", "/brush clipboard", "use main")
    expect(server, (0, -60, 3), "gold_block")
    expect(server, (0, -59, 3), "diamond_block")
    player.slowly("/undo")
    expect(server, (0, -60, 3), "air")
    expect(server, (0, -59, 3), "air")
    server.ask("fill 4 -60 0 4 -59 0 air", "filled")
    player.leave()


def global_masks(server, tester):
    """`//gmask` for commands, brushes and `//paste`, but not for `/undo`; `//gsmask` and `//history`."""
    player = builder(server, tester, name="Masker")
    grass, dirt = AIM, (0, -62, 3)

    def tells(line, *parts):
        start = len(player.heard)
        player.slowly(line)
        until = time.monotonic() + 5
        while True:
            told = " ".join(" ".join(words) for _, words in player.heard[start:])
            if all(part in told for part in parts):
                return
            assert time.monotonic() < until, f"{line}: {told}"
            time.sleep(0.05)

    player.slowly("//pos1 0,-62,3", "//pos2 0,-61,3", "//gmask dirt", "//set gold_block")
    expect(server, dirt, "gold_block")
    stays(server, grass, "grass_block")
    # Nothing there is dirt now, and undo needs none.
    tells("//set stone", "global mask dirt", "//gmask")
    tells("//history", "//set gold_block")
    player.slowly("/undo")
    expect(server, dirt, "dirt")

    player.slowly("/brush sphere glass 1", "use main")
    expect(server, dirt, "glass")
    stays(server, grass, "grass_block")
    player.slowly("/undo", "/none")
    expect(server, dirt, "dirt")

    server.ask("fill 4 -60 0 4 -59 0 gold_block", "filled")
    server.ask("setblock 0 -60 4 dirt", "Changed")
    player.slowly("//pos1 4,-60,0", "//pos2 4,-59,0", "//copy", "//rotate 90", "//paste")
    expect(server, (0, -60, 4), "gold_block")
    stays(server, (0, -59, 4), "air")
    player.slowly("//gmask", "//gsmask gold_block", "//set gold_block,air", "//set air")
    stays(server, (4, -60, 0), "gold_block")
    player.slowly("//gsmask")
    tells("/patterns voronoi", "#voronoi[10][stone,dirt]")
    server.ask("fill 4 -60 0 4 -59 0 air", "filled")
    server.ask("setblock 0 -60 4 air", "Changed")
    player.leave()


def transforms(server, tester):
    """`//gtransform` for commands and brushes, `/transform` for one brush, and what `/undo` makes of it."""
    server.ask("forceload add 240 208 271 223", "force load")
    for line in ("//world overworld", "//pos1 250,-50,210", "//pos2 253,-47,213", "/placement pos1"):
        server.say(line)
    source, moved = (250, -50, 210), (257, -47, 210)
    server.say("//gtransform #offset[7][3][0]")
    assert " 64 " in f" {run(server, '//set gold_block')}"
    # Over the edge of a chunk and of a section.
    expect(server, moved, "gold_block")
    assert server.is_block(source, "air")
    run(server, "/undo")
    assert server.is_block(moved, "air")
    server.say("//gtransform #scale[2][1][1]&#rotate[0][90][0]&#pattern[glass]")
    assert " 128 " in f" {run(server, '//set gold_block')}"
    run(server, "/undo")
    server.say("//gtransform #spread[3][3][3]")
    run(server, "//fill gold_block 2")
    run(server, "/undo")
    server.say("//gtransform")
    server.say("/placement")
    server.ask("//count gold_block,glass", "0 of 64")

    player = builder(server, tester, name="Shifter")
    above, higher = (0, -57, 3), (0, -53, 3)
    player.slowly("/brush sphere gold_block 1", "/transform #offset[0][4][0]", "use main")
    expect(server, above, "gold_block")
    stays(server, AIM, "grass_block")
    player.slowly("/undo", "//gtransform #offset[0][4][0]", "use main")
    expect(server, higher, "gold_block")
    stays(server, above, "air")
    player.slowly("/undo", "/transform", "//gtransform", "use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    stays(server, higher, "air")
    player.leave()


def whole_builds(server, tester):
    """`#fullcopy` with a brush and a command, from the clipboard, a file and a folder, and its undo."""
    server.ask("forceload add 272 208 303 239", "force load")
    chest = "chest[facing=west]{Items:[{Slot:0b,id:'minecraft:diamond',count:3}]}"
    player = builder(server, tester, name="Settler")
    server.ask("setblock 0 -60 0 gold_block", "Changed")
    server.ask("setblock 0 -58 0 chest[facing=west]{Items:[{Slot:0b,id:diamond,count:3}]}", "Changed")
    player.slowly("//pos1 0,-60,0", "//pos2 0,-58,0", "//copy")
    player.slowly("/schem save posts/chest", "/brush scatter #fullcopy 4 5 2")
    server.ask("fill 0 -60 0 0 -58 0 air", "filled")
    # The lowest layer is a surface too.
    for line in ("//world overworld", "//pos1 -6,-64,-3", "//pos2 6,-58,9"):
        server.say(line)

    def standing(count):
        until = time.monotonic() + 5
        for block in ("gold_block", "chest"):
            while f" {count} of " not in f" {(told := server.ask(f'//count {block}', ' of [0-9,]+'))}":
                assert time.monotonic() < until, told
                time.sleep(0.05)

    player.slowly("use main")
    standing(5)
    player.slowly("/undo")
    standing(0)
    expect(server, AIM, "grass_block")
    player.leave()

    # Over the edges of chunks, and turned.
    for line in ("//pos1 285,-60,221", "//pos2 290,-60,226"):
        server.say(line)
    assert " 72 " in f" {run(server, '//set #fullcopy[posts/chest]')}"
    expect(server, (288, -60, 224), "gold_block")
    expect(server, (288, -58, 224), chest)
    assert server.is_block((288, -59, 224), "air")
    run(server, "/undo")
    expect(server, (288, -58, 224), "air")
    assert " 72 " in f" {run(server, '//set #fullcopy[posts/][true][true]')}"
    expect(server, (290, -58, 226), "chest{Items:[{Slot:0b,id:'minecraft:diamond',count:3}]}")
    run(server, "/undo")
    expect(server, (290, -58, 226), "air")
    server.ask("//set #fullcopy[posts/gone]", "posts/gone")


def previews(server, tester):
    """`/visualize` shows one player what the next click changes, nobody else, and leaves nothing false."""
    player = builder(server, tester, name="Seer")
    other = builder(server, tester, name="Other")
    other.go(8.5, -60, 0.5)
    # Far enough: a client gets no false blocks around its own body.
    aim, glass = (0, -61, 4), None
    player.slowly("look 0 20")

    def seen(who=None):
        who = who or player
        start = len(who.heard)
        who.do(f"seen {glass}")
        return int(who.wait_for("seen", start)[0])

    def sees(count, seconds=5):
        """Waits until the player sees so many false blocks, and checks that it stays like that."""
        until = time.monotonic() + seconds
        while (now := seen()) != count:
            assert time.monotonic() < until, f"{now} false blocks instead of {count}"
            time.sleep(0.05)
        time.sleep(0.5)
        assert seen() == count, f"{seen()} false blocks instead of {count}"
        assert seen(other) == 0, "the other player sees them too"

    def sees_between(low, high):
        """The same for a number that chance or a border decides: gives it."""
        until, before = time.monotonic() + 10, -1
        # They come in several packets, so the number has to stay for a while.
        while not low < (now := seen()) < high or now != before:
            assert time.monotonic() < until, f"{now} false blocks, not between {low} and {high}"
            before = now
            time.sleep(0.5)
        sees(now)
        return now

    def golden():
        answer = server.ask("//count gold_block,gold_ore", "Matching blocks")
        return int(re.search(r"Matching blocks: ([\d,]+)", answer)[1].replace(",", ""))

    def clicks(count):
        """A click changes as many blocks as were shown."""
        before = golden()
        player.do("use main")
        # The click tells nothing, so the blocks are counted.
        until = time.monotonic() + 5
        while (changed := golden() - before) != count:
            assert time.monotonic() < until, f"{changed} blocks changed, {count} were shown"
            time.sleep(0.05)
        time.sleep(0.5)
        assert (changed := golden() - before) == count, f"{changed} blocks changed, {count} were shown"

    for line in ("//world overworld", "//pos1 -20,-64,-20", "//pos2 20,-50,20"):
        server.say(line)
    start = len(player.heard)
    player.slowly("/brush sphere gold_block 2", "/visualize 1")
    *at, glass = player.wait_for("block", start)
    assert tuple(map(int, at)) == aim, at
    sees(1)
    player.slowly("/visualize")
    count = sees_between(20, 1000)
    stays(server, aim, "grass_block")
    # Another target, and back again.
    player.slowly("look 180 20")
    time.sleep(0.5)
    sees(count)
    player.slowly("look 0 20")
    sees(count)
    clicks(count)
    player.slowly("/undo")
    expect(server, aim, "grass_block")

    # Random blocks, some of which stay as they are.
    player.slowly("/mask %50", "/mat gold_block,gold_ore")
    some = sees_between(0, count)
    clicks(some)
    player.slowly("/undo", "/mask")
    sees(count)

    # Another item, another click with the wheel, and none.
    player.slowly("slot 4")
    sees(0)
    player.slowly("slot 0")
    sees(count)
    start = len(player.heard)
    player.slowly("/size 60")
    sees(0)
    assert any(words[0] == "entity" for _, words in player.heard[start:]), "no frame around a large click"
    player.slowly("/size 2")
    sees(count)
    player.slowly("/visualize 0")
    sees(0)
    player.slowly("/visualize 2")
    sees(count)
    player.slowly("/none")
    sees(0)

    # Another world and back: the client begins anew.
    player.slowly("/brush sphere gold_block 2", "/visualize 2")
    sees(count)
    start = len(player.heard)
    server.say(f"execute in the_nether run tp {player.name} 0.5 200 0.5")
    player.wait_for("at", start)
    # Up, or the preview shows the bedrock above the Nether as soon as it is loaded there.
    player.slowly("look 0 -60")
    sees(0)
    server.say(f"execute in overworld run tp {player.name} 0.5 -60 0.5")
    time.sleep(1)
    player.slowly("look 0 20")
    sees(count)
    # Who leaves and comes back sees it again.
    player.leave()
    player = builder(server, tester, name="Seer")
    player.slowly("look 0 20")
    sees(count)
    # From here on it is protected: a part of the sphere.
    server.ask("probe protect 1", "protected: 1")
    player.slowly("//wea")
    player.do("look 0 19")
    some = sees_between(0, count)
    clicks(some)
    player.slowly("/undo")
    expect(server, aim, "grass_block")
    server.ask("probe protect 1000000", "protected: 1000000")
    player.slowly("//wea", "look 0 20")
    sees(count)

    server.ask(f"soulshale plugins disable {ID}", "is disabled", 30)
    sees(0)
    server.ask(f"soulshale plugins enable {ID}", "is enabled", 30)
    sees(count)
    player.slowly("/none")
    sees(0)
    for who in (player, other):
        who.leave()


def client_mod(server, tester):
    """A client with the mod for outlines is told each selection, one without it nothing."""
    channel = "worldedit:cui"
    player = builder(server, tester, name="Drawer")
    other = builder(server, tester, name="Plain")

    def told(who, start=0):
        return [w[1:] for _, w in who.heard[start:] if w[0] == "message" and w[1] != "minecraft:brand"]

    def sent(line, start, count=1):
        """Waits until the client has sent a line so many times, and gives when."""
        until = time.monotonic() + 20
        while len(times := [at for at, w in player.heard[start:] if w == ["sent", *line.split()]]) < count:
            assert time.monotonic() < until, f"{line} was sent {len(times)} times"
            time.sleep(0.02)
        return times

    def tells(line, *lines):
        """What the mod hears after a command, and that nothing more comes."""
        start = len(player.heard)
        player.do(line)
        sent(line, start)
        until = time.monotonic() + 5
        while len(told(player, start)) < len(lines) and time.monotonic() < until:
            time.sleep(0.02)
        time.sleep(0.3)
        heard = told(player, start)
        assert heard == [[channel, one] for one in lines], f"{line}: {heard}"

    for who in (player, other):
        who.slowly("//sel cuboid", "//pos1 0,-61,0", "//pos2 3,-60,1")
    time.sleep(0.3)
    assert not told(player), told(player)
    # Only a client whose mods listen is told that we do.
    player.do("message minecraft:register some:mod")
    start = len(player.heard)
    player.do(f"message minecraft:register some:mod\0{channel}")
    assert player.wait_for("message", start) == ["minecraft:register", channel]
    for nonsense in ("x", "v|", "v|-1", "v|" + "9" * 20_000, "s|cuboid"):
        player.do(f"message {channel} {nonsense}")
    tells("//size")
    box = ("s|cuboid", "p|0|0|-61|0|16", "p|1|3|-60|1|16")
    # A client that greets again and again is answered once a second.
    start, greeting = len(player.heard), f"message {channel} v|3"
    player.do(*[greeting] * 200)
    times = sent(greeting, start, 200)
    time.sleep(1)
    answers, took = told(player, start), times[-1] - times[0]
    count = len(answers) // len(box)
    assert answers == [[channel, one] for one in box] * count, answers
    assert 1 <= count <= 1 + int(took + 0.5), f"{count} answers in {took:.2f} s"
    tells("//size")
    tells("/souledit cui", *box)
    tells("//expand 1 up", "s|cuboid", "p|0|0|-61|0|24", "p|1|3|-59|1|24")
    tells("//sel cyl", "s|cylinder", "cyl|1|-60|0|2|1", "mm|-61|-59")
    # These two change the selection in the background.
    tells("//sel cuboid", "s|cuboid", "p|0|0|-61|0|24", "p|1|3|-59|1|24")
    tells("//trim grass_block", "s|cuboid", "p|0|0|-61|0|8", "p|1|3|-61|1|8")
    tells("//sel fuzzy=bedrock", "s|cuboid")
    server.say("fill 0 -40 0 2 -40 0 minecraft:gold_block")
    tells("//sel fuzzy=gold_block", "s|cuboid")
    tells("//pos1 0,-40,0", "s|cuboid", "p|0|0|-40|0|3", "p|1|2|-40|0|3")
    # Each world has its own selection.
    start = len(player.heard)
    server.say(f"execute in the_nether run tp {player.name} 0 100 0")
    player.wait_for("message", start)
    assert told(player, start) == [[channel, "s|cuboid"]], told(player, start)
    player.leave()
    assert not told(other), told(other)
    other.leave()


def blocks_of_the_player(server, tester):
    player = builder(server, tester, name="Holder")

    def sets(line, block):
        player.slowly(line)
        expect(server, (20, -58, 20), block)

    def refuses(line, *parts):
        start = len(player.heard)
        player.slowly(line)
        time.sleep(0.5)
        told = " ".join(" ".join(words) for _, words in player.heard[start:])
        assert all(part in told for part in parts), f"{line}: {told}"

    log = 'oak_log[block_state={axis:"x"}]'
    for slot, item in (("weapon.offhand", log), ("hotbar.1", "gold_block"), ("hotbar.2", "wheat_seeds")):
        player.give(slot, item)
    player.give("hotbar.3", "water_bucket")
    server.ask("setblock 18 -58 20 chest[facing=west]{Items:[{Slot:0b,id:diamond,count:3}]}", "Changed")
    server.ask("setblock 19 -58 20 oak_log[axis=z]", "Changed")
    player.slowly("//pos1 20,-58,20", "//pos2 20,-58,20")
    sets("//set offhand", "oak_log[axis=x]")
    sets("//set offhand[axis=z]", "oak_log[axis=z]")
    # An item stands for the kind of block, whatever its state.
    sets("//replace offhand slot2", "gold_block")
    sets("//set slot3", "wheat[age=0]")
    for line in ("//set hand", "//set slot4", "//set slot9"):
        refuses(line, "There is no block")
    stays(server, (20, -58, 20), "wheat[age=0]")
    player.slowly("slot 1")
    sets("//set hand", "gold_block")
    player.slowly("slot 0")

    # The block at the first position comes with its state and data.
    player.slowly("//pos1 18,-58,20")
    sets("//set pos1", "chest[facing=west]{Items:[{Slot:0b,id:'minecraft:diamond',count:3}]}")
    player.slowly("/undo")
    # The next command reads this block when it is typed.
    expect(server, (19, -58, 20), "oak_log[axis=z]")
    player.slowly("//pos1 19,-58,20")
    sets("//replace !pos1 dirt", "dirt")
    stays(server, (19, -58, 20), "oak_log[axis=z]")
    refuses("//replace slot9 dirt", "There is no block")

    # A brush and a tool keep what was there when they were bound.
    player.slowly("/brush sphere slot2 0")
    player.give("hotbar.1", "diamond_block")
    player.slowly("use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo", "/mat slot2", "use main")
    expect(server, AIM, "diamond_block")
    player.slowly("/undo", "/repl slot2")
    player.give("hotbar.1", "gold_block")
    player.slowly("click main 0 -1 3")
    expect(server, AIM, "diamond_block")
    player.slowly("/undo", "/none")
    expect(server, AIM, "grass_block")

    # The console holds nothing, but may have a first position.
    server.ask("forceload add 32 32 63 63", "force|marked")
    server.ask("setblock 33 -58 33 oak_log[axis=x]", "Changed")
    for line in ("//world overworld", "//pos1 33,-58,33", "//pos2 34,-58,33"):
        server.say(line)
    server.ask("//set hand", "hold items|hand")
    run(server, "//set pos1")
    expect(server, (34, -58, 33), "oak_log[axis=x]")
    run(server, "//set air")
    server.ask("fill 18 -58 20 20 -58 20 air", "filled")
    player.leave()


def count(server, selector):
    """How many entities there are."""
    answer = server.ask(f"execute if entity @e[{selector}]", r"Test (passed|failed)")
    return int(answer.rsplit(" ", 1)[1]) if "passed" in answer else 0


def has_biome(server, at, biome):
    x, y, z = at
    answer = server.ask(f"execute if biome {x} {y} {z} {biome}", r"Test (passed|failed)")
    return "passed" in answer


def biomes(server, _):
    server.ask("forceload add 100 100 131 131", "force load")
    for line in ("//world overworld", "//pos1 101,-60,101", "//pos2 121,-50,111"):
        server.say(line)
    inside, outside = (121, -50, 111), (121, -49, 111)
    before = server.ask("/biomeinfo", r"100\.00 %")
    for line, biome, changed in (
        ("//setbiome desert", "desert", "2,541 "),
        ("//replacebiome #is_overworld jungle", "jungle", "2,541 "),
        ("//replacebiome desert,ice_spikes plains", "jungle", "0 "),
        ("//undo", "desert", "2,541 "),
    ):
        answer = run(server, line)
        assert re.search(rf"(^|\W){changed}blocks", answer), answer
        assert has_biome(server, inside, biome), f"no {biome} after {line}"
        assert not has_biome(server, outside, biome), f"{biome} outside after {line}"
    server.ask("/biomeinfo", r"100\.00 % · minecraft:desert")
    run(server, "//undo")
    assert server.ask("/biomeinfo", r"100\.00 %").split("%")[1] == before.split("%")[1]
    server.ask("/biomelist cherry", "minecraft:cherry_grove")
    server.ask("/listchunks", r"7, 6 · r\.0\.0")


def entities(server, tester):
    player = builder(server, tester, name="Farmer")
    # What other checks have dropped.
    server.say("kill @e[type=item]")
    # A peaceful world has no monsters.
    server.ask("difficulty easy", "Easy|easy")
    still = "NoAI:1b,PersistenceRequired:1b"
    for kind, x, data in (
        ("husk", 5, still),
        ("husk", 30, still),
        ("cow", 5, still),
        ("item", 6, "Item:{id:diamond,count:3}"),
        ("chest_minecart", 7, "Items:[{Slot:0b,id:diamond,count:5}]"),
        ("item_frame", 8, "Item:{id:diamond,count:1},Fixed:1b"),
    ):
        server.ask(f"summon {kind} {x} -60 5 {{Tags:[t],{data}}}", "Summoned")
    for line, kind, left in (
        ("/butcher 10", "husk", 1),
        ("/butcher 10 -a", "cow", 0),
        ("/remove items 10", "item", 0),
        ("/remove minecarts 10", "chest_minecart", 0),
        ("/remove itemframes 10", "item_frame", 0),
    ):
        before = count(server, f"type={kind},tag=t")
        each_done(player, line)
        time.sleep(0.5)
        assert count(server, f"type={kind},tag=t") == left, line
        # Nothing drops what it held.
        assert count(server, "type=item") <= 1, f"{line} has dropped something"
        each_done(player, "//undo")
        time.sleep(0.5)
        assert count(server, f"type={kind},tag=t") == before, f"//undo of {line}"
    found = server.ask("data get entity @e[type=chest_minecart,limit=1] Items", "entity data")
    assert "count: 5" in found, found
    server.say("//world overworld")
    server.ask("/butcher", "[1-9] mobs removed")
    assert count(server, "type=husk,tag=t") == 0
    start = len(server.lines)
    player.slowly("/chunkinfo")
    server.say("kill @e[tag=t]")
    server.ask("difficulty peaceful", "Peaceful|peaceful")
    player.leave()
    assert not any("ERROR" in line for line in server.lines[start:]), server.lines[start:]


def tools(server, tester):
    player = builder(server, tester, name="Tooler")
    click, hit, on_top = "click main 0 -1 3", "break 0 -1 3", (0, -60, 3)
    player.slowly("/tool tree", click)
    expect(server, on_top, "oak_log")
    player.slowly("/undo")
    expect(server, on_top, "air")
    player.slowly("/repl gold_block", click)
    expect(server, AIM, "gold_block")
    # A left click only takes the block, also in creative mode.
    start = len(player.heard)
    player.slowly("break 2 -1 0")
    hears(player, start, "now places minecraft:grass_block")
    player.slowly(click)
    expect(server, AIM, "grass_block")
    stays(server, (2, -61, 0), "grass_block")
    player.slowly("/undo")
    expect(server, AIM, "gold_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    player.slowly("/tool stacker 3", click)
    expect(server, (0, -58, 3), "grass_block")
    stays(server, (0, -57, 3), "air")
    player.slowly("/undo")
    expect(server, on_top, "air")
    player.slowly("/tool cycler", hit, click)
    expect(server, AIM, "grass_block[snowy=true]")
    player.slowly("/undo")
    expect(server, AIM, "grass_block[snowy=false]")
    player.slowly("/floodfill glass 1", click)
    expect(server, (1, -61, 3), "glass")
    stays(server, (2, -61, 3), "grass_block")
    player.slowly("/undo")
    expect(server, AIM, "grass_block")
    player.slowly("/tool lrbuild air stone", "use main")
    expect(server, on_top, "stone")
    player.slowly("/undo")
    expect(server, on_top, "air")
    server.ask("setblock 0 -57 3 oak_log", "Changed")
    player.slowly("/deltree", "click main 0 3 3")
    expect(server, (0, -57, 3), "air")
    player.slowly("/info")
    parts, until = ("minecraft:grass_block[", "0, -61, 3", "Light above it: 1", "plains"), time.monotonic() + 10
    while True:
        start = len(player.heard)
        player.slowly(click)
        time.sleep(0.5)
        told = " ".join(" ".join(words) for _, words in player.heard[start:])
        if not (missing := [part for part in parts if part not in told]):
            break
        # The server computes the light of the last edits a little later.
        assert missing == [parts[2]] and time.monotonic() < until, f"no {missing} in {told}"
    # The wand's item is no wand for who has unbound it.
    player.slowly("/none", click)
    stays(server, on_top, "air")
    player.leave()


def pickaxe(server, tester):
    player = builder(server, tester, name="Miner")
    server.say(f"gamemode survival {player.name}")
    player.give("hotbar.0", "iron_pickaxe")
    server.ask("fill 0 -60 4 2 -60 4 iron_ore", "filled")
    player.slowly("break 0 0 4")
    stays(server, (0, -60, 4), "iron_ore")
    player.slowly("//", "break 0 0 4")
    expect(server, (0, -60, 4), "air")
    stays(server, (1, -60, 4), "iron_ore")
    item = "execute if entity @e[type=item,nbt={Item:{id:\"minecraft:raw_iron\"}}]"
    assert "passed" in server.ask(item, r"Test (passed|failed)"), "nothing dropped"
    player.slowly("/undo")
    expect(server, (0, -60, 4), "iron_ore")
    player.slowly("/sp recursive 4", "break 0 0 4")
    expect(server, (2, -60, 4), "air")
    player.slowly("/undo")
    expect(server, (2, -60, 4), "iron_ore")
    player.slowly("/,", "break 0 0 4")
    stays(server, (0, -60, 4), "iron_ore")
    server.say("kill @e[type=item]")
    server.ask("fill 0 -60 4 2 -60 4 air", "filled")
    player.leave()


def goes_to(player, line, *to):
    """Fails unless a line takes the player there."""
    start = len(player.heard)
    player.slowly(line)
    at = [float(n) for n in player.wait_for("at", start, 5)]
    assert at == list(to), f"{line}: at {at}"


def walls(server, tester):
    player = builder(server, tester, name="Walker")
    server.ask("fill -2 -60 2 2 -58 3 stone", "filled")
    goes = partial(goes_to, player)

    player.slowly("look 0 0")
    goes("/thru", 0.5, -60, 4.5)
    player.slowly("look 180 0")
    goes("/jumpto", 0.5, -57, 3.5)
    player.go(*HOME)
    player.give("hotbar.0", "compass")
    player.slowly("look 0 0")
    goes("use main", 0.5, -60, 4.5)
    player.go(*HOME)
    # A left click on the ground: it goes to the block in view, not to the clicked one.
    goes("break 0 -1 0", 0.5, -57, 2.5)
    server.ask("fill -2 -60 2 2 -58 3 air", "filled")
    player.leave()


def heights(server, tester):
    player = builder(server, tester, name="Climber")
    server.ask("setblock 0 -50 0 stone", "Changed")

    def goes(line, y):
        goes_to(player, line, 0.5, y, 0.5)

    goes("/up 3", -57)
    expect(server, (0, -58, 0), "glass")
    player.slowly("/undo")
    expect(server, (0, -58, 0), "air")
    # The stone is in the way: the player stays.
    start = len(player.heard)
    player.slowly("/up 9")
    hears(player, start, "in the way")
    # The server may repeat a position that a slow client has not confirmed in time.
    moved = [words for _, words in player.heard[start:] if words[0] == "at" and words[1:] != ["0.5", "-57", "0.5"]]
    assert not moved, moved
    goes("/ceil", -52)
    expect(server, (0, -53, 0), "glass")
    goes("/descend", -60)
    goes("/ascend 2", -49)
    server.ask("setblock 0 -49 0 stone", "Changed")
    goes("/!", -48)
    goes("/up 3 -f", -45)
    assert "1b" in server.ask(f"data get entity {player.name} abilities.flying", "entity data")
    stays(server, (0, -46, 0), "air")
    server.ask("fill 0 -53 0 0 -49 0 air", "filled")
    player.leave()


def other_plugins(server, tester):
    """The probe reads and sets the selection of a player, as another plugin does."""
    player = builder(server, tester, name="Selector")

    def reads(expected):
        found = server.ask(f"probe read {player.name}", "read: ").split("read: ")[1]
        assert found == expected, f"read {found!r}, not {expected!r}"

    def selects(text, done=True, who=player.name):
        answer = server.ask(f"probe select {who} {text}", "selected: ")
        assert answer.endswith(str(done).lower()), f"{text!r}: {answer}"

    # The default of a new session.
    reads("|")
    player.slowly("//pos1 1,-60,2", "//pos2 -3,-58,4", "//drawsel on")
    box = "cuboid minecraft:overworld 1,-60,2 -3,-58,4"
    reads(f"{box}|")
    time.sleep(0.5)
    start = len(player.heard)
    polygon = "poly2d minecraft:overworld -60 -58 0,0 6,0 0,6"
    selects(polygon)
    time.sleep(0.5)
    assert sum(words[0] == "entity" for _, words in player.heard[start:]) > 9, "no outline of the selection another plugin has set"
    reads(f"{polygon}|")
    player.slowly("//set stone")
    expect(server, (3, -58, 3), "stone")
    stays(server, (4, -58, 4), "air")
    player.slowly("/undo")
    expect(server, (3, -58, 3), "air")

    nobody = "00000000-0000-4000-8000-000000000001"
    for text in ("other sphere", "cuboid", "cuboid moon 0,0,0 1,1,1", "cuboid a%20b 0,0,0 1,1,1", "poly2d x 0 1 0,0"):
        selects(text, done=False)
    selects(box, done=False, who=nobody)
    selects("", done=False, who="x")
    reads(f"{polygon}|")

    # In another world, chosen or not.
    nether = "cuboid minecraft:the_nether 0,40,0 1,41,1"
    selects(nether)
    reads(f"{polygon}|")
    player.slowly("//world the_nether")
    reads(f"{nether}|minecraft:the_nether")
    player.slowly("//world")
    # A player's command runs on the owner of their world.
    start = len(player.heard)
    player.slowly(f"/probe select {player.name} {box}")
    hears(player, start, "chat selected: true")
    player.slowly("//sel sphere", "//pos1 0,-60,0", "//pos2 3,-60,0")
    reads("other sphere|")
    selects("")
    reads("|")
    player.leave()


def placeholders(server, tester):
    """The probe asks for our values and has one itself, which a changed text names."""
    config = next(server.folder.glob("plugins/**/souledit/config.toml"))
    texts = config.parent / "lang/en_us.json"
    texts.parent.mkdir(exist_ok=True)
    texts.write_text(json.dumps({"souledit.common.unknown-biome": "{probe_rank} no %s, {nobody_knows}, {souledit_selection_volume}"}))
    server.ask("souledit reload", "up to date|again|read")
    player = builder(server, tester, name="Watcher")

    def asked(names):
        text = "|".join(f"%souledit_{name}%" for name in names.split())
        return server.ask(f"probe ask {player.name} {text}", "asked: ").split("asked: ")[1]

    def reads(names, expected):
        assert re.fullmatch(expected, found := asked(names)), f"{names}: {found!r}, not {expected!r}"

    server.ask("forceload add 512 512 767 767", "force|marked")
    player.slowly("//pos1 512,-60,512", "//pos2 521,-56,519")
    reads("selection_size selection_volume edit_progress edits_waiting limit_changes colour", r"10x5x8\|400\|\|0\|-1\|%souledit_colour%")
    # What the player types and what a placeholder answers stay as they are.
    start = len(player.heard)
    player.do("//setbiome {probe_rank}")
    told = " ".join(player.wait_for("chat", start))
    # The WASM layer skips a plugin that asks itself, so its own value stays as it is written.
    volume = "{souledit_selection_volume}" if server.wasm else "400"
    expected = "SoulEdit » [Watcher {probe_rank} %s] no {probe_rank}, {nobody_knows}, " + volume
    assert told == expected, f"{told!r}, not {expected!r}"
    server.say("//setbiome {probe_rank}")
    server.wait_for(re.escape("[nobody {probe_rank} %s] no {probe_rank}, {nobody_knows}"), 10)

    player.slowly("//set stone")
    expect(server, (521, -56, 519), "stone")
    time.sleep(0.2)
    reads("last_changed edit_progress server_running", r"400\|\|0")
    player.slowly("//pos1 512,-60,512", "//pos2 767,250,767", "//set 50%stone,50%dirt", "//set stone")
    until = time.monotonic() + 30
    running = r"\d+\|[1-9]\d*\|1\|1\|1"
    while not re.fullmatch(running, found := asked("edit_progress edit_changed edits_waiting server_running server_waiting")):
        assert time.monotonic() < until, f"{found!r} while an edit runs"
    player.slowly("//cancel")
    while asked("server_running edit_progress") != "0|":
        assert time.monotonic() < until, "the edit does not end"
    # What is still being undone would change the blocks of the next check here.
    start = len(player.heard)
    player.slowly("/undo 2")
    until = time.monotonic() + 60
    while not any("Edits undone: 2." in " ".join(words) for _, words in player.heard[start:]):
        assert time.monotonic() < until, "no undo"
        time.sleep(0.05)
    expect(server, (521, -56, 519), "air")
    player.leave()
    texts.unlink()
    server.ask("souledit reload", "up to date|again|read")


def generation(server, _):
    """Each command that builds, and its undo, high above the ground or on the grass."""
    server.ask("forceload add 64 64 111 111", "force load")
    for line in ("//world overworld", "//pos1 80,0,80", "//pos2 84,4,84", "/placement pos1"):
        server.say(line)
    at = (80, 0, 80)
    for line, count, place, block in (
        ("//sphere stone 3", None, (80, -3, 80), "stone"),
        ("//sphere stone 1,2,3 -r", None, (83, 2, 80), "stone"),
        ("//hsphere glass 1", 18, (80, 1, 80), "glass"),
        ("//cyl gold_block 1 3", 27, (81, 2, 80), "gold_block"),
        ("//hcyl gold_block 1 -2", 16, (80, -1, 81), "gold_block"),
        ("//cone stone 4 6", None, (80, 5, 80), "stone"),
        ("//cone stone 6 9 -h 2", None, (80, 8, 80), "stone"),
        ("//pyramid sandstone 3", 35, (80, 2, 80), "sandstone"),
        ("//hpyramid sandstone 3", 25, (82, 0, 82), "sandstone"),
        ("//generate stone x^2+y^2+z^2<1.1", None, (80, 2, 82), "stone"),
        ("//g -h stone x^2+y^2+z^2<1.1", None, (80, 2, 82), "stone"),
        ("//g -o white_wool data=x;1", 125, (84, 3, 81), "yellow_wool"),
    ):
        told = run(server, line)
        assert count in (None, changed(told)), f"{line}: {told}"
        assert changed(told) > 0, f"{line}: {told}"
        expect(server, place, block)
        run(server, "//undo")
        expect(server, place, "air")
        assert server.is_block(at, "air"), f"{line} is left after its undo"

    def is_desert():
        return "passed" in server.ask("execute if biome 84 2 82 desert", r"Test (passed|failed)")

    run(server, "//gb desert x>0")
    assert is_desert(), "the biome has not changed"
    run(server, "//undo")
    assert not is_desert(), "the biome is still there after its undo"

    server.say("//pos1 88,-60,88")
    for line in ("/forestgen 15 birch 10", "/pumpkins 20"):
        assert changed(run(server, line)) > 20, line
        run(server, "//undo")
        left = server.ask("execute if blocks 72 -60 72 103 -50 103 72 0 72 all", r"Test (passed|failed)")
        assert "passed" in left, f"something of {line} is left"

    for corners, block in (("64,0,64 95,20,95", "stone"), ("64,-20,64 95,-1,95", "deepslate")):
        first, second = corners.split()
        for line in (f"//pos1 {first}", f"//pos2 {second}"):
            server.say(line)
        run(server, f"//set {block}")
    server.say("//pos2 95,20,95")
    # One try gave 529 to 991 blocks in 490 tries, once 464.
    found = 0
    for _ in range(3):
        found += changed(run(server, "//ores"))
        run(server, "//undo")
    assert 1500 < found < 15000, f"{found} blocks of ore in three tries"
    found = changed(run(server, "//ore deepslate sculk 20 100 50 -20 20"))
    # 120 tries gave 1,456 to 2,167.
    assert 1200 < found < 2500, f"{found} blocks in veins"
    assert changed(run(server, "//replace sculk deepslate")) == found, "veins of something else"
    found = changed(run(server, "//caves 8 100 1 -20 20"))
    assert 1000 < found < 60000, f"{found} blocks of caves"
    assert changed(run(server, "//undo")) == found, "the caves are not filled again"
    run(server, "//set air")


def rare_patterns(server, tester):
    """Noise, colours, light, slope, and patterns that count from the clicked block or remember."""
    server.ask("forceload add 208 208 223 223", "force load")
    for line in ("//world overworld", "//pos1 208,-60,208", "//pos2 223,-45,223"):
        server.say(line)

    def count(mask):
        told = server.ask(f"//count {mask}", r"[\d,]+ of [\d,]+, ")
        return int(re.search(r"([\d,]+) of [\d,]+, ", told)[1].replace(",", ""))

    def lit(mask, blocks):
        """The server computes light a moment after the blocks."""
        until = time.monotonic() + 10
        while count(mask) != blocks:
            assert time.monotonic() < until, f"{mask} does not match {blocks} blocks"

    run(server, "//set #simplex[4][stone,dirt]")
    assert 1200 < count("stone") < 2900, "the shares of the noise are wrong"
    run(server, "/undo")
    # The first of the server's blocks with this colour on maps.
    run(server, "//set #color[#993333]")
    assert count("mangrove_planks") == 4096
    run(server, "//replace mangrove_planks #lighten[false]")
    assert count("mangrove_planks,#air") == 0
    run(server, "/undo")
    assert count("mangrove_planks") == 4096
    run(server, "/undo")
    lit("#skylight[15][15]", 4096)
    server.ask("setblock 215 -52 215 glowstone", "Changed")
    lit("#blocklight[14][14]", 6)
    run(server, "//replace #blocklight[14][14] glass")
    assert count("glass") == 6
    run(server, "/undo")
    server.ask("setblock 215 -52 215 air", "Changed")
    server.say("//pos1 208,-61,208")
    assert count("/[0d][0d][-o]") == 256
    # Steps of stone, two blocks high, on level grass.
    for z in range(4):
        server.ask(f"fill 210 -60 {213 + z} 220 {-59 + 2 * z} {213 + z} stone", "filled")
    server.ask("setblock 209 -60 209 glowstone", "Changed")
    assert count("#brightness[15][15]") == 1
    assert count("#opacity[15][15]") == count("#fullcube") > 256
    assert count("#opacity[0][0]") == count("#air")
    assert count("#surfaceangle[40][90]") == count("/[40d][90d][-o]") > 0
    assert count("#surfaceangle[0][90][2]") > count("#surfaceangle[0][90]")
    run(server, "//replace stone #anglecolor")
    assert count("stone") == 0, "a slope stays as light as it was"
    run(server, "/undo")
    run(server, "//replace stone #saturate[153][51][51][255]")
    assert count("stone") == 0
    run(server, "/undo")
    server.say("//replace stone #saturate[153][51][51][0]")
    assert count("stone") == 11 * 20, "a colour that does not count changes blocks"
    server.say("//pos1 208,-61,208")
    server.ask("fill 208 -60 208 223 -45 223 air", "filled")

    player = builder(server, tester, name="Painter")
    player.slowly("/brush sphere #buffer[gold_block] 0", "use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo", "use main")
    stays(server, AIM, "grass_block")
    player.slowly("/brush sphere #~[=x==0&&y==0&&z==0?41:-1] 1", "use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo", "/none")
    expect(server, AIM, "grass_block")
    player.leave()


def reloaded_tags(server, tester):
    """Tags of a data pack that change while the server runs, for new edits and a brush bound before."""
    server.ask("forceload add 240 240 255 255", "force load")
    for line in ("//world overworld", "//pos1 240,-60,240", "//pos2 255,-57,255"):
        server.say(line)
    pack = server.folder / "world/datapacks/trial"

    def reload(told, block, biome):
        """Gives the tags new entries and waits until a mask with them is answered so."""
        for kind, entry in (("block", block), ("worldgen/biome", biome)):
            file = pack / f"data/trial/tags/{kind}/some.json"
            file.parent.mkdir(parents=True, exist_ok=True)
            file.write_text(json.dumps({"values": [entry]}))
        until = time.monotonic() + 20
        server.say("reload")
        while not re.search(told, server.ask("//count ##trial:some", r"[\d,]+ of [\d,]+, |trial:some")):
            assert time.monotonic() < until, f"the tag does not become {block}"
            time.sleep(0.2)

    pack.mkdir(parents=True)
    meta = {"description": "Trial", "min_format": 100, "max_format": 9999}
    (pack / "pack.mcmeta").write_text(json.dumps({"pack": meta}))
    run(server, "//set stone")
    reload(r"1,024 of", "stone", "plains")
    player = builder(server, tester, name="Tagger")
    player.slowly("/brush sphere ##trial:some 0", "use main")
    expect(server, AIM, "stone")
    player.slowly("/undo")
    run(server, "//replacebiome #trial:some desert")
    reload(r"(^|\D)0 of", "gold_block", "desert")
    player.slowly("use main")
    expect(server, AIM, "gold_block")
    player.slowly("/undo", "/none")
    expect(server, AIM, "grass_block")
    run(server, "//set ##trial:some")
    assert server.is_block((255, -57, 255), "gold_block")
    assert "1,024 " in run(server, "//replacebiome #trial:some jungle")
    # The numbers in the history mean the same as before.
    for block, biome in (("gold_block", "desert"), ("stone", "desert"), ("stone", "plains")):
        run(server, "//undo")
        assert server.is_block((255, -57, 255), block) and has_biome(server, (255, -57, 255), biome)
    run(server, "//set air")
    player.leave()
    shutil.rmtree(pack)
    server.say("reload")


def updates(server, tester):
    """Blocks that react to an edit, only when asked, also across the border of two chunks."""
    config = next(server.folder.glob("plugins/**/souledit/config.toml"))
    before = config.read_text()
    assert before.count("neighbors = false") == 1, "config.toml has no default for side effects"
    server.ask("forceload add 800 800 831 831", "force loaded")

    def select(low, high):
        for number, corner in enumerate((low, high), 1):
            server.say(f"//pos{number} {','.join(map(str, corner))}")

    server.say("//world overworld")
    ends = (814, -60, 808), (817, -60, 808)
    alone, joined = (f"oak_fence[east={is_joined},west={is_joined}]" for is_joined in ("false", "true"))
    border = [(815, -60, 808), (816, -60, 808)]
    select(*ends)
    run(server, "//set oak_fence")
    for at in border:
        stays(server, at, alone)
    server.ask("//update", r"\b4 blocks updated in")
    for at in border:
        expect(server, at, joined)
    run(server, "//undo")
    # The setting is the default for everybody who has not switched, as the console may have before.
    config.write_text(before.replace("neighbors = false", "neighbors = true"))
    server.ask("souledit reload", "up to date|again|read")
    player = builder(server, tester, name="Undecided")
    player.slowly(*(f"//pos{number} {','.join(map(str, end))}" for number, end in enumerate(ends, 1)))
    each_done(player, "//set oak_fence")
    for at in border:
        expect(server, at, joined)
    each_done(player, "//undo")
    expect(server, border[0], "air")
    config.write_text(before)
    server.ask("souledit reload", "up to date|again|read")
    each_done(player, "//set oak_fence")
    for at in border:
        expect(server, at, alone)
        stays(server, at, alone)
    each_done(player, "//undo")
    expect(server, border[0], "air")
    player.leave()
    # Water behind a wall stays, and flows when an edit takes the wall away.
    wall, water, open_side = (815, -60, 815), (814, -60, 815), (814, -60, 816)
    for at, block in ((wall, "stone"), (water, "water")):
        select(at, at)
        run(server, f"//set {block}")
    select(wall, wall)
    run(server, "//set air")
    for at in (wall, open_side):
        stays(server, at, "air")
    run(server, "//undo")
    server.ask("//perf neighbors on", "neighbors: on")
    run(server, "//set air")
    for at in (wall, open_side):
        expect(server, at, "water[level=1]")
    select(*ends)
    run(server, "//set oak_fence")
    for at in border:
        expect(server, at, joined)
    run(server, "//undo")
    # What reacts beside the edit, across the border: a lamp, and a torch that loses its hold.
    server.ask("setblock 816 -60 808 redstone_lamp", "Changed")
    server.ask("setblock 815 -60 807 stone", "Changed")
    server.ask("setblock 816 -60 807 wall_torch[facing=east]", "Changed")
    select((815, -60, 808), (815, -60, 808))
    run(server, "//set redstone_block")
    expect(server, (816, -60, 808), "redstone_lamp[lit=true]")
    select((815, -60, 807), (815, -60, 807))
    run(server, "//set air")
    expect(server, (816, -60, 807), "air")
    # An undo brings back what the edit has replaced, but not the torch.
    run(server, "//undo")
    expect(server, (815, -60, 807), "stone")
    stays(server, (816, -60, 807), "air")
    # Sand falls, and stays where it is after the undo.
    select((810, -50, 820), (820, -50, 822))
    run(server, "//set sand")
    expect(server, (815, -50, 821), "air")
    expect(server, (815, -60, 821), "sand", 10)
    run(server, "//undo")
    stays(server, (815, -60, 821), "sand")
    server.ask("//perf neighbors off", "neighbors: off")
    run(server, "//set sand")
    stays(server, (815, -50, 821), "sand")
    # A torch loses its hold beside an edit, but not where the player may change nothing.
    server.ask("fill 812 -60 803 815 -60 803 stone", "filled")
    server.ask("setblock 813 -60 804 wall_torch[facing=south]", "Changed")
    server.ask("setblock 816 -60 803 wall_torch[facing=east]", "Changed")
    server.ask("probe protect 816", "protected: 816")
    player = builder(server, tester, name="Neighbor")
    # Operators pass protection until they switch that off.
    player.slowly("//wea", "//perf neighbors on", "//pos1 812,-60,803", "//pos2 817,-60,803", "//set air")
    expect(server, (813, -60, 804), "air")
    expect(server, (815, -60, 803), "air")
    stays(server, (816, -60, 803), "wall_torch")
    player.leave()
    server.ask("probe protect 1000000", "protected: 1000000")
    select((800, -60, 800), (831, -50, 831))
    run(server, "//set air")


def reading(server, _):
    """The commands that read the selection or the clipboard."""
    server.ask("forceload add 144 144 175 175", "force load")
    for line in ("//world overworld", "//pos1 150,-50,150", "//pos2 153,-48,155"):
        server.say(line)
    run(server, "//set oak_log")
    server.say("//copy")
    server.say("//pos1 144,-60,144")
    server.say("//pos2 175,-41,175")
    for line, told in (
        ("//count oak_log", r"72 of 20,480, 0\.351 %"),
        ("//distr", r"99\.648 % · minecraft:air · 20,408"),
        ("//distr -d -m !air", r"100\.000 % · minecraft:oak_log\[axis=y\] · 72"),
        ("//distr -p 1", r"minecraft:oak_log\[axis=y\] · 72"),
        ("//distr -c", r"100\.000 % · minecraft:oak_log · 72"),
        ("//trim", r"Selected blocks: 72\."),
        ("//trim stone", "No block of the selection"),
    ):
        server.ask(line, told)
    run(server, "//set air")


def changed(told):
    """The number of blocks in the message of an edit."""
    return int(re.search(CHANGED, told)[1].replace(",", ""))


def utility(server, tester):
    """Each command around the player with its undo, in a pit below HOME: 3 x 3 x 2 blocks."""
    player = builder(server, tester, name="Digger")
    low, high = "-1 -62 -1", "1 -61 1"
    middle, floor, corner = (0, -61, 0), (0, -62, 0), (1, -62, 1)

    def tries(line, before, after, **around):
        """`before` fills the pit; `after` are places with what the command makes of them."""
        # Strict: without updates, so that fluids do not flow away.
        server.say(f"fill {low} {high} {before} strict")
        for command in around.get("setup", ()):
            server.say(command)
        player.go(0.5, around.get("y", -61), 0.5)
        expect(server, floor, around.get("floor", before))
        old = {at: around.get("old", before) for at, _ in after}
        player.slowly(line)
        for at, block in after:
            expect(server, at, block)
        player.slowly("//undo")
        for at, block in old.items():
            expect(server, at, block)

    tries("//fill gold_block 5 2", "air", [(middle, "gold_block"), (corner, "gold_block")])
    tries("//fillr gold_block 5", "air", [(middle, "gold_block"), (corner, "gold_block")])
    tries("//drain 5", "water", [(middle, "air"), (corner, "air")])
    tries("/fixwater 5", "water[level=3]", [(middle, "water[level=0]"), (corner, "water[level=0]")])
    tries("/fixlava 5", "lava[level=2]", [(middle, "lava[level=0]"), (corner, "lava[level=0]")], y=-60)
    tries("/removeabove 2 1", "stone", [(middle, "air")])
    tries("/removebelow 2 1", "stone", [(corner, "air")])
    tries("/removenear stone 3", "stone", [(middle, "air"), (corner, "air")])
    tries("/replacenear 3 stone gold_block", "stone", [(middle, "gold_block"), (corner, "gold_block")])
    tries("/snow 5", "stone", [((0, -60, 0), "snow[layers=1]")], y=-60, old="air")
    tries("/thaw 5", "ice", [(middle, "water")], y=-60)
    tries("/green 5", "dirt", [(middle, "grass_block")], y=-60)
    tries("/extinguish 5", "air", [(floor, "air")], setup=("setblock 0 -62 0 fire strict",), floor="fire", old="fire")
    server.say(f"fill {low} {high} dirt")
    server.say("fill -1 -61 -1 1 -61 1 grass_block")
    player.leave()


def defaults(server, tester):
    """A radius nobody types comes from the settings, after a reload and without joining again."""
    player = builder(server, tester, name="Patient")
    config = next(server.folder.glob("plugins/**/souledit/config.toml"))
    before = config.read_text()
    assert "removenear-radius = 50\n" in before, "config.toml has no defaults of commands"

    def removes(radius):
        """Whether /removenear reaches as far as the radius says and no further."""
        server.ask("//help /removenear", re.escape(f"[radius={radius}]"))
        server.say("fill -3 -59 0 3 -59 0 gold_block")
        player.go(*HOME)
        expect(server, (3, -59, 0), "gold_block")
        player.slowly("/removenear gold_block")
        expect(server, (radius - 1, -59, 0), "air")
        stays(server, (radius, -59, 0), "gold_block")
        player.slowly("//undo")

    for radius in (3, 2):
        config.write_text(before.replace("removenear-radius = 50\n", f"removenear-radius = {radius}\n"))
        server.ask("souledit reload", "up to date")
        removes(radius)
    config.write_text(before.replace("removenear-radius = 50\n", "removenear-radius = 0\n"))
    line = before[: before.index("removenear-radius")].count("\n") + 1
    server.ask("souledit reload", rf"config\.toml:{line}: defaults\.removenear-radius")
    server.ask("//help /removenear", r"\[radius=2\]")
    config.write_text(before)
    server.ask("souledit reload", "up to date")
    server.say("fill -3 -59 0 3 -59 0 air")
    player.leave()


def deleted_chunks(server, _):
    """Deletes 8 chunks in a row but the first, which stays loaded with the ring around it, and
    brings them back, also after a restart."""
    server.say("//world overworld")
    corner, kept = (2175, -50, 2063), (2048, -50, 2048)

    def load():
        server.ask("forceload add 2048 2048 2175 2063", "force load")

    def delete():
        """Lets go of all chunks but the first and deletes the selection."""
        server.ask("forceload remove 2064 2048 2175 2063", "force load")
        # The server lets go of them once they are saved. Until then none is deleted.
        until = time.monotonic() + 30
        while True:
            time.sleep(1)
            server.ask("delchunks", "That deletes 8 chunks")
            start = len(server.lines)
            told = server.ask("//confirm", "chunks? deleted|No chunk was deleted", 60)
            if "No chunk" not in told:
                break
            assert time.monotonic() < until, "the server does not let go of the chunks"
        assert "4 chunks deleted" in told, told
        server.wait_for("4 stay because something keeps them loaded", 5, start)

    load()
    for line in ("//pos1 2048,-50,2048", "//pos2 2175,-50,2063"):
        server.say(line)
    run(server, "//set stone")
    delete()
    server.ask("delchunks -o 30d", "up to 8 chunks")
    server.ask("//confirm", "stay because they were saved more recently", 60)
    load()
    expect(server, corner, "air", 60)
    server.ask("//undo", "4 chunks were left out", 60)
    expect(server, kept, "air")
    # They are there again, so the old ones come back only once the new ones are gone.
    server.ask("restorechunks", "4 stay as they are", 60)
    delete()
    server.stop()
    server.start()
    server.ask_loaded("//world overworld", "Commands now work|minecraft:overworld")
    server.ask("restorechunks 2", "4 chunks brought back", 60)
    load()
    expect(server, corner, "stone", 60)
    run(server, "//set air")


def same_name(server, _):
    """What was done in a world stays with that world when another one gets its name, over a restart too,
    and is there again when the world is. One command gives it to a world that has lost its identity."""
    name = "mine"
    folder = server.folder / "world/dimensions/minecraft" / name
    first, second = server.folder / "first-world", server.folder / "second-world"
    other = "another world than before with the same name"

    def comes(is_other):
        start = len(server.lines)
        server.ask(f"probe create {name}", "created")
        server.wait_for(rf"Loaded world {name}\b", 20, start)
        server.ask(f"execute in minecraft:{name} run forceload add 0 0", "force|marked", 20)
        assert any(other in line for line in server.lines[start:]) == is_other, server.lines[start:]
        server.ask_loaded(f"//world {name}", "Commands now work|minecraft:mine")

    def leaves(to):
        server.ask(f"probe unload {name}", rf"Unloaded world {name}\b", 20)
        if to:
            shutil.move(folder, to)

    def has(block):
        answer = server.ask(f"execute in minecraft:{name} if block 3 100 3 {block}", r"Test (passed|failed)")
        assert "passed" in answer, f"no {block} in {name}"

    comes(False)
    for line in ("//pos1 0,100,0", "//pos2 7,103,7", "//placement pos1"):
        server.say(line)
    run(server, "//set stone")
    has("stone")

    leaves(first)
    comes(True)
    has("air")
    server.ask("//undo", "made in another world")
    server.ask("//frb * 20 10m", "no such edits here")
    run(server, "//set glass")
    run(server, "//undo")
    has("air")
    server.ask("//undo", "made in another world")

    leaves(second)
    shutil.move(first, folder)
    comes(True)
    run(server, "//undo")
    has("air")
    run(server, "//redo")
    server.stop()
    server.start()
    comes(False)
    has("stone")

    leaves(None)
    for file in ("data/paper/metadata.dat", "uid.dat"):
        (folder / file).unlink(missing_ok=True)
    comes(True)
    server.ask("//undo", "made in another world")
    server.ask(f"souledit takeback {name}", "has the history of the world before it")
    run(server, "//undo")
    has("air")

    server.stop()
    known = next((server.folder / "plugins").rglob("souledit/worlds.json"))
    known.write_text("{")
    server.start()
    server.wait_for(r"worlds\.json: The file is damaged", 5)
    assert known.with_name("worlds.json.damaged").exists()
    comes(False)
    run(server, "//redo")
    has("stone")
    leaves(None)
    server.ask("//world overworld", "Commands now work|overworld")
    shutil.rmtree(folder)


def three_worlds(server, tester):
    """Edits in three worlds at once that need more chunks than the server keeps for one plugin (512):
    copies keep what they have read, and //set beside them has to get along with what is left."""
    side, blocks = 320, "819,200"
    worlds = ("overworld", "the_nether", "the_end")

    def at_once(copies, line):
        """Has the players and the console work side by side until all are done."""
        starts = [len(player.heard) for player in players]
        for player in players:
            player.do(copies)
        assert blocks in (told := run(server, line, 120)), told
        for player, start in zip(players, starts):
            told = " ".join(player.wait_for("chat", start, 120))
            assert blocks in told, f"{player.name}: {told}"

    def let_go():
        """All chunks are unloaded, so nothing keeps them any more."""
        places = [(world, 8192) for world in worlds] + [("overworld", 12288)]
        until = time.monotonic() + 60
        for world, x in places:
            for dx in range(0, side, 64):
                for z in range(0, side, 64):
                    ask = f"execute in {world} if loaded {x + dx} 100 {z}"
                    while "passed" in server.ask(ask, "Test (passed|failed)"):
                        assert time.monotonic() < until, f"{x + dx} {z} in {world} stays loaded"
                        time.sleep(0.2)

    def corners(x):
        return f"//pos1 {x},100,0", f"//pos2 {x + side - 1},107,{side - 1}"

    players = [server.join(tester, name) for name in ("Over", "Nether", "End")]
    for player, world in zip(players, worlds):
        player.slowly(f"//world {world}", *corners(8192))
    for line in ("//world overworld", *corners(12288)):
        server.say(line)
    time.sleep(0.5)
    at_once("//set stone", "//set stone")
    let_go()
    at_once("//copy", "//set glass")
    let_go()
    told = server.ask("//count glass", "Matching blocks", 60)
    assert f"Matching blocks: {blocks} of" in told, told
    at_once("//set air", "//set air")
    for player in players:
        player.leave()


def older_files(server, _):
    """Files of older versions of the game: what is in them is upgraded, and //cancel ends that."""
    folder = next(server.folder.glob("plugins/**/souledit/config.toml")).parent / "schematics"
    old_files.of_1_16(folder / "old-116.schem", (320, -60, 320))
    old_files.of_1_13(folder / "old-113.schem", (320, -60, 328))
    old_files.structure_of_1_13(folder / "old-structure.nbt")
    # The WASM build has memory for about ten layers.
    old_files.full_chests(folder / "old-chests.schem", (320, -60, 320), 8 if server.wasm else 40)
    server.ask("forceload add 320 320 351 351", "force load")
    for line in ("//world overworld", "//pos1 320,-60,332", "//placement pos1"):
        server.say(line)

    def data(at, path):
        x, y, z = at
        return server.ask(f"data get block {x} {y} {z} {path}", "block data|no block entity|No elements")

    # The chests of the largest file take seconds.
    server.say("/schem load old-chests.schem")
    time.sleep(1.5)
    server.ask("//cancel", r"Cancelled\. Nothing was loaded", 5)

    start = len(server.lines)
    server.ask("/schem load old-116.schem", "is in your clipboard", 30)
    server.wait_for("does not know: mod:lamp", 5, start)
    run(server, "//paste -oeb")
    expect(server, (320, -60, 320), "dirt_path")
    expect(server, (321, -60, 320), "chest[facing=east]")
    expect(server, (322, -60, 320), "oak_sign[rotation=4]")
    expect(server, (323, -60, 320), "air")
    sword = data((321, -60, 320), "Items")
    for part in ("Slot: 3b", "count: 1", "Old sword", '"minecraft:damage": 7'):
        assert part in sword, f"no {part} in {sword}"
    sign = data((322, -60, 320), "front_text")
    assert all(f"Line {line}" in sign for line in range(1, 5)), sign
    assert count(server, "type=pig,name=Olaf") == 1, "the pig is missing"
    assert has_biome(server, (321, -59, 321), "windswept_hills"), "the biome is another one"
    run(server, "//undo")
    assert count(server, "type=pig,name=Olaf") == 0, "the pig is still there"

    server.ask("/schem load old-113.schem", "is in your clipboard", 30)
    run(server, "//paste -o")
    expect(server, (320, -60, 328), "smooth_stone_slab[type=bottom]")
    expect(server, (321, -60, 328), "oak_sign[rotation=4]")
    assert "Line 1" in (sign := data((321, -60, 328), "front_text")), sign
    run(server, "//undo")

    server.ask("/schem load old-structure.nbt", "is in your clipboard", 30)
    run(server, "//paste -e")
    expect(server, (320, -60, 332), "smooth_stone_slab[type=bottom]")
    expect(server, (321, -60, 332), "trapped_chest[facing=north]")
    assert "minecraft:trapped_chest" in (kind := data((321, -60, 332), "id")), kind
    slabs = data((321, -60, 332), "Items")
    assert "smooth_stone_slab" in slabs and "count: 5" in slabs, slabs
    assert count(server, "type=armor_stand,name=Bert") == 1, "the armour stand is missing"
    run(server, "//undo")


def files_with_numbers(server, _):
    """A .schematic from before Minecraft 1.13: what its numbers and data mean, also across chunks."""
    folder = next(server.folder.glob("plugins/**/souledit/config.toml")).parent / "schematics"
    old_files.of_1_12(folder / "numbers.schematic", (320, -60, 352))
    server.ask("forceload add 320 352 351 367", "force|marked")
    for line in ("//world overworld", "//pos1 320,-60,352", "//placement pos1"):
        server.say(line)
    start = len(server.lines)
    server.ask("/schem load numbers", "is in your clipboard", 30)
    server.wait_for("does not know: 253", 5, start)
    server.wait_for("//perf neighbors on", 5, start)
    run(server, "//paste -oe")
    for at, block in {
        (0, 0, 0): "red_wool",
        (1, 0, 0): "blue_bed",
        (2, 0, 0): "red_banner[rotation=4]",
        (3, 0, 0): "oak_sign[rotation=4]",
        (4, 0, 0): "oak_door[half=lower,facing=east,hinge=right]",
        (4, 1, 0): "oak_door[half=upper,facing=east,hinge=right]",
        (5, 0, 0): "air",
        (15, 0, 0): "chest[facing=south,type=right]",
        (16, 0, 0): "chest[facing=south,type=left]",
        (15, 0, 2): "oak_leaves[distance=1,persistent=false]",
    }.items():
        x, y, z = at
        expect(server, (320 + x, -60 + y, 352 + z), block)
    wool = server.ask("data get block 335 -60 352 Items", "block data|No elements")
    assert "red_wool" in wool and "count: 5" in wool, wool
    sign = server.ask("data get block 323 -60 352 front_text", "block data|No elements")
    assert "Line 1" in sign, sign
    assert count(server, "type=armor_stand,name=Kurt") == 1, "the armour stand is missing"
    server.say("//pos2 351,-59,354")
    server.ask("//update", "blocks updated in")
    expect(server, (326, -60, 352), "oak_fence[east=true]")
    run(server, "//undo")

    # What the server does not take leaves the clipboard as it is.
    old_files.full_of_pots(folder / "pots.schematic")
    server.ask("/schem load pots", "would take more memory to upgrade than the server allows", 60)
    run(server, "//paste -o")
    expect(server, (320, -60, 352), "red_wool")
    run(server, "//undo")


def contents_before_1_12(server, _, taken=True):
    """What is in the chests, signs and entities of .schematic files from 1.9 to 1.11. What is broken or
    older costs only itself. Before `soulshale.data` 1.12 the server has `taken` nothing up to 1.10."""
    folder = next(server.folder.glob("plugins/**/souledit/config.toml")).parent / "schematics"
    corner = (320, -60, 368)
    x, y, z = corner
    server.ask("forceload add 320 368 335 383", "force|marked")
    for line in ("//world overworld", f"//pos1 {x},{y},{z}", "//placement pos1"):
        server.say(line)

    def block(east, path):
        return server.ask(f"data get block {x + east} {y} {z} {path}", "block data|no block entity|No elements")

    def entity(selector, path):
        return server.ask(f"data get entity @e[{selector},limit=1] {path}", "entity data|No entity|No elements")

    for version in ("1.9", "1.10", "1.11"):
        old_files.before_1_12(folder / f"of-{version}.schematic", corner, version)
        is_there = taken or version == "1.11"
        start = len(server.lines)
        server.ask(f"/schem load of-{version}.schematic", "is in your clipboard", 30)
        blocks, entities = (2, 1) if is_there else (5, 4)
        server.wait_for(f"The data of {blocks} chests, signs and other blocks could not be upgraded", 5, start)
        server.wait_for(f"{entities} entities could not be upgraded", 5, start)
        run(server, "//paste -oe")
        for east, name in enumerate(("chest", "oak_sign[rotation=4]", "spawner", "chest", "chest", "red_wool")):
            expect(server, (x + east, y, z), name)
        assert "minecraft:" not in (broken := block(3, "Items")), broken
        assert "minecraft:" not in (older := block(4, "Items")), older
        if is_there:
            items = block(0, "Items")
            for part in (
                "count: 5",
                "minecraft:red_wool",
                '"minecraft:damage": 7',
                '"minecraft:sharpness": 5',
                "minecraft:swiftness",
                "minecraft:zombified_piglin_spawn_egg",
            ):
                assert part in items, f"{version}: no {part} in {items}"
            sign = block(1, "front_text")
            assert all(f"Line {line}" in sign for line in range(1, 5)), sign
            assert "minecraft:skeleton" in (made := block(2, "SpawnData")), made
            frame = f"type=item_frame,x={x + 5},y={y},z={z + 1},distance=..2"
            assert "minecraft:clock" in (item := entity(frame, "Item")), item
            assert f"I; {x + 5}, {y}, {z + 1}" in (place := entity(frame, "block_pos")), place
            helmet = entity(f'type=armor_stand,name="Stand {version}"', "equipment")
            assert "minecraft:golden_helmet" in helmet, helmet
            carried = entity(f'type=donkey,name="Donkey {version}"', "Items")
            assert "minecraft:red_wool" in carried, carried
        stands = count(server, f'type=armor_stand,name="Stand {version}"')
        assert stands == is_there, f"{version}: {stands} armour stands"
        run(server, "//undo")


def snapshots(server, _):
    """What is destroyed after a backup comes back out of it: out of one of the server's own, the
    same as a .zip, and a copy of the folder. The WASM build sees only the copy: the server hands out
    the others."""
    plugin = next(server.folder.glob("plugins/**/souledit/config.toml")).parent
    backups = server.folder / "backups"
    ours = plugin / "backups" if server.wasm else backups
    ours.mkdir(exist_ok=True)
    chest, sign, wall = (513, -58, 513), (514, -58, 513), (520, -55, 520)
    pig = "type=pig,name=Berta"
    server.ask("forceload add 512 512 543 543", "force|marked")
    for line in ("//world overworld", "//pos1 512,-60,512", "//pos2 543,-50,543"):
        server.say(line)
    run(server, "//set stone")
    items = '{Items:[{Slot:3b,id:"minecraft:diamond",count:5}]}'
    server.ask(f"setblock {' '.join(map(str, chest))} chest[facing=east]{items}", "Changed the block")
    server.ask(f"setblock {' '.join(map(str, sign))} oak_sign[rotation=4]", "Changed the block")
    server.say(f"setblock {' '.join(map(str, wall))} oak_stairs[facing=west]")
    server.ask('summon pig 515 -50 515 {CustomName:"Berta",NoAI:1b,NoGravity:1b,Invulnerable:1b}', "Summoned")
    server.ask("soulshale backup before-griefing", r"[Bb]ackup.*before-griefing.*", 20)
    until = time.monotonic() + 60
    while not (made := [f for f in backups.glob("*before-griefing.manifest")]):
        assert time.monotonic() < until, "the server made no backup"
        time.sleep(0.2)
    own = made[0].stem
    server.ask("soulshale backup export before-griefing", r"\.zip", 20)
    while not (packed := [f for f in backups.glob("exports/*.zip")]):
        assert time.monotonic() < until, "the server exported no backup"
        time.sleep(0.2)
    server.ask("save-all flush", "Saved the")
    shutil.copy(packed[0], backups / "world-2026-01-02_10-00-00.zip")
    shutil.copytree(server.folder / "world", ours / "world-2026-01-01")

    def comes_back(line, name):
        """Destroys everything, brings it back and looks for it."""
        run(server, "//set air")
        server.say(f"kill @e[{pig}]")
        start = len(server.lines)
        run(server, line)
        server.wait_for(name, 5, start)
        expect(server, wall, "oak_stairs[facing=west]")
        expect(server, chest, "chest[facing=east]")
        expect(server, sign, "oak_sign[rotation=4]")
        expect(server, (543, -50, 543), "stone")
        there = server.ask(f"data get block {' '.join(map(str, chest))} Items", "block data|No elements")
        assert "count: 5" in there, there

    start = len(server.lines)
    server.say("snapshot list")
    for name in (own, "world-2026-01-02", "world-2026-01-01"):
        server.wait_for(name, 10, start)
    comes_back("restore", own)
    assert count(server, pig) == 0, "the pig is back without -e"
    run(server, "//undo")
    expect(server, wall, "air")
    server.ask("snapshot use world-2026-01-02_10-00-00", "is now world-2026-01-02", 10)
    comes_back("restore -e", "world-2026-01-02")
    assert count(server, pig) == 1, "the pig is missing"
    server.ask("snapshot before 2026-01-02", "is now world-2026-01-01", 10)
    comes_back("restore -b", "world-2026-01-01")
    server.ask("snapshot after 2026-01-02", "is now world-2026-01-02", 10)
    server.ask("snapshot sel 3", "is now world-2026-01-01", 10)
    server.ask("snapshot use latest", own, 10)
    run(server, "//set air")
    server.say(f"kill @e[{pig}]")


def snapshots_with_numbers(server, _):
    """Backups of Minecraft 1.2 to 1.12 give their blocks, data, biomes and entities back, as far as
    the server knows them, and `//undo` takes them away again."""
    plugin = next(server.folder.glob("plugins/**/souledit/config.toml")).parent
    backups = plugin / "backups" if server.wasm else server.folder / "backups"
    x, y, z = corner = (544, 64, 512)
    region = f"r.{x >> 9}.{z >> 9}.mca"
    # The day in the name is the number of the version.
    names = {version: f"world-2017-12-{int(version[2:]):02}" for version in old_files.DATA_VERSIONS}
    for version, name in names.items():
        old_files.region_with_numbers(backups / name / "region" / region, corner, version)
    server.ask(f"forceload add {x} {z} {x + 31} {z + 15}", "force|marked")
    for line in ("//world overworld", f"//pos1 {x},{y - 1},{z}", f"//pos2 {x + 31},{y + 15},{z + 15}"):
        server.say(line)
    run(server, "//set stone")
    start = len(server.lines)
    server.say("snapshot list")
    server.wait_for(names["1.12"], 10, start)
    crystal = f"type=end_crystal,x={x},y={y},z={z},dx=31,dy=15,dz=15"

    for version, name in names.items():
        number = int(version[2:])
        start = len(server.lines)
        run(server, f"restore -be {name}")
        server.wait_for("does not know: 253", 5, start)
        server.wait_for("do not join the blocks beside them yet", 5, start)
        if number < 9:
            server.wait_for("1 entities were left out: they are stored as before", 5, start)
        if number < 8:
            server.wait_for("The data of 1 chests, signs and other blocks is stored as before", 5, start)
        for east, south, block in (
            (0, 0, "red_wool"),
            (1, 0, "blue_bed" if number > 11 else "red_bed"),
            (2, 0, "oak_sign[rotation=4]"),
            (3, 0, "stone"),
            (4, 0, "oak_fence[east=false]"),
            (6, 0, f"oak_door[half=lower,hinge={'right' if number > 2 else 'left'}]"),
            (7, 0, "flower_pot"),
            (8, 0, "potted_poppy"),
            (9, 0, "potted_fern"),
            (10, 0, "air"),
            (15, 0, "chest[facing=south,type=right]"),
            (16, 0, "chest[facing=south,type=left]"),
            (15, 2, "oak_leaves[distance=1,persistent=false]"),
            (16, 2, "oak_log[axis=y]"),
        ):
            expect(server, (x + east, y, z + south), block)
        expect(server, (x, y - 1, z), "air")
        wool = server.ask(f"data get block {x + 15} {y} {z} Items", "block data|No elements")
        assert ("red_wool" in wool and "count: 5" in wool) == (number > 7), f"{version}: {wool}"
        sign = server.ask(f"data get block {x + 2} {y} {z} front_text.messages", "block data|No elements")
        for line in ("Line 1", "Line 2") if number > 7 else ("1999", '"Line" 2', "Line 3"):
            assert line in sign, f"{version}: {sign}"
        assert has_biome(server, (x + 8, y + 4, z + 8), "desert"), "the biome is another one"
        assert count(server, "type=pig,name=Paula") == (number > 8), f"{version}: the pig"
        assert count(server, crystal) == 1, f"{version}: the crystal is missing"
        if number == 2:
            # It had no id and gets the same one each time.
            run(server, f"restore -e {name}")
            assert count(server, crystal) == 1, "the crystal is there twice"
            run(server, "//undo")
        run(server, "//undo")
        expect(server, (x, y, z), "stone")
        expect(server, (x + 15, y, z), "stone")
        assert not has_biome(server, (x + 8, y + 4, z + 8), "desert"), "the biome is still there"
        assert count(server, "type=pig,name=Paula") == 0, "the pig is still there"
        assert count(server, crystal) == 0, "the crystal is still there"

    server.say("//perf neighbors on")
    run(server, f"restore {names['1.12']}")
    expect(server, (x + 4, y, z), "oak_fence[east=true]")
    server.say("//perf neighbors off")
    run(server, "//undo")
    # The stone from before, which would be in the way of others.
    run(server, "//undo")
    expect(server, (x, y, z), "air")


def litematica(server, _):
    """A file of Litematica: listed, loaded, with its regions, data and entities in their places."""
    folder = next(server.folder.glob("plugins/**/souledit/config.toml")).parent / "schematics"
    old_files.litematic(folder / "builds" / "two.litematic")
    server.ask("forceload add 352 320 383 351", "force load")
    for line in ("//world overworld", "//pos1 352,-60,340", "//placement pos1"):
        server.say(line)
    server.ask("/schem list builds", "two.litematic")
    answer = server.ask("/schem load builds/two", "is in your clipboard", 30)
    assert "litematic" in answer, answer
    run(server, "//paste -e")
    expect(server, (352, -60, 340), "chest")
    expect(server, (353, -60, 340), "dirt_path")
    # The first, one whose number lies in two longs, and the last.
    for at, block in (((352, -58, 343), "glass"), ((353, -58, 347), "gold_block"), ((356, -58, 347), "gold_block")):
        expect(server, at, block)
    items = server.ask("data get block 352 -60 340 Items", "block data|no block entity|No elements")
    for part in ("Slot: 3b", "diamond_sword", '"minecraft:damage": 7'):
        assert part in items, f"no {part} in {items}"
    pig = server.ask("data get entity @e[type=pig,name=Hugo,limit=1] Pos", "entity data|No entity")
    assert "[353.5d, -60.0d, 340.5d]" in pig, pig
    run(server, "//undo")
    assert count(server, "type=pig,name=Hugo") == 0, "the pig is still there"


def builders(server, tester):
    """One permission brings those of a builder, but none that is denied, and goes with all of them,
    also when the settings are read again."""
    player = server.join(tester, name="Builder", op=False)

    def may(line, allowed):
        """Fails unless the player soon may, or may not, use a command."""
        until = time.monotonic() + 10
        while True:
            start = len(player.heard)
            player.slowly(line)
            # Whoever is no operator is kicked for more than ten lines in a row.
            time.sleep(0.8)
            told = " ".join(" ".join(words) for _, words in player.heard[start:])
            if told and ("nknown" not in told) == allowed:
                return
            assert time.monotonic() < until, f"{line}, allowed: {allowed}, told: {told}"

    preset = "souledit.preset.builder"
    may("//limits", False)
    server.ask("probe deny Builder souledit.version", "denied")
    server.ask(f"probe grant Builder {preset}", "granted")
    may("//limits", True)
    may("/souledit version", False)
    may("//fast", False)
    server.ask("souledit reload", "up to date")
    may("//limits", True)
    may("/souledit version", False)
    server.ask(f"probe deny Builder {preset}", "denied")
    may("//limits", False)
    player.leave()

    # The same from the permission plugin, which can answer differently in each world.
    server.ask(f"probe answer {preset} allow overworld", "answers")
    server.ask("probe answer souledit.version deny", "answers")
    player = server.join(tester, name="Builder", op=False)
    may("//limits", True)
    may("/souledit version", False)
    server.ask("probe answer souledit.version unset", "answers")
    may("/souledit version", True)
    server.ask("probe answer souledit.limits deny", "answers")
    may("//limits", False)
    may("/souledit version", True)
    for world, allowed in (("the_nether", False), ("overworld", True)):
        server.ask(f"execute in {world} run tp Builder 0 100 0", "Teleported")
        may("/souledit version", allowed)
        may("//limits", False)
    server.ask("probe answer souledit.limits unset", "answers")
    may("//limits", True)
    # What another plugin denies for a while is there again afterwards, also if we have looked since.
    server.ask("probe deny Builder souledit.limits 100", "denied")
    server.ask("souledit reload", "up to date")
    may("//limits", False)
    may("//limits", True)
    server.ask(f"probe answer {preset} unset overworld", "answers")
    may("//limits", False)
    player.leave()


def switched_off(server, _):
    """The plugin is switched off in the middle of an edit and of a save: what was changed can be
    undone afterwards, and no half file is left."""
    folder = next(server.folder.glob("plugins/**/souledit/config.toml")).parent / "schematics"
    server.ask("forceload add 512 512 639 639", "force|marked")
    area = ("//world overworld", "//pos1 512,70,512", "//pos2 639,197,639")

    def off_and_on():
        server.ask(f"soulshale plugins disable {ID}", "is disabled", 30)
        server.ask(f"soulshale plugins enable {ID}", "is enabled", 30)
        server.ask_loaded(area[0], "Commands now work in")
        for line in area:
            server.say(line)

    def left():
        return server.ask("//count !air", "Matching blocks", 60)

    for line in area:
        server.say(line)
    start = len(server.lines)
    server.say("//set 50%stone,50%dirt")
    until = time.monotonic() + 30
    while server.is_block((512, 70, 512), "air"):
        assert time.monotonic() < until, "the edit does not begin"
    off_and_on()
    late = [line for line in server.lines[start:] if "did not end in time" in line]
    assert not late, late
    run(server, "//undo")
    assert "blocks: 0 of" in (answer := left()), answer

    run(server, "//set 50%stone,50%dirt")
    server.ask("//copy", "clipboard", 60)
    server.say("//schem save half")
    off_and_on()
    assert not (parts := [*folder.glob("*.part")]), parts
    run(server, "//undo")
    assert "blocks: 0 of" in (answer := left()), answer


def rollback(server, tester):
    """Two players change the same blocks in turn. After a restart a click tells who it was, and what
    one of them has done is taken back, but nothing of the other one and nothing done by hand."""
    since = len(server.lines)
    server.ask("forceload add 560 560 575 575", "force|marked")
    anna, ben = (server.join(tester, name=name) for name in ("Anna", "Ben"))
    for player, area, block, there in (
        (anna, ("560,-60,560", "575,-57,575"), "stone", (560, -57, 575)),
        (ben, ("560,-60,560", "575,-57,567"), "glass", (560, -57, 560)),
        (anna, ("568,-60,560", "575,-57,575"), "gold_block", (575, -57, 575)),
    ):
        player.slowly("//world overworld", *(f"//pos{n} {at}" for n, at in enumerate(area, 1)))
        player.slowly(f"//set {block}")
        expect(server, there, block)
    server.ask("setblock 574 -57 574 chest", "Changed the block")
    for player in (anna, ben):
        player.leave()
    if broken := [l for l in server.lines[since:] if re.search(r"ERROR|panicked|crashed", l)]:
        raise AssertionError(broken[0])
    server.stop()
    server.start()

    ben = server.join(tester, name="Ben")
    ben.give("hotbar.0", "stick")
    ben.go(571.5, -56, 563.5)

    def told(line):
        """What Ben reads after a line."""
        start = len(ben.heard)
        ben.slowly(line)
        time.sleep(0.5)
        return " ".join(" ".join(words) for _, words in ben.heard[start:])

    ben.do("slot 0")
    assert "stick" in (answer := told("//inspect")), answer
    answer = told("click main 1 -1 0")
    parts = ("572, -57, 563", "Anna", "glass → gold_block", "//set gold_block", "Ben", "stone → glass", "air → stone")
    for part in parts:
        assert part in answer, f"no {part} in {answer}"

    for line in ("//world overworld", "//pos1 568,-57,568", "//placement pos1"):
        server.say(line)
    start = len(server.lines)
    # Two quarters become air but for the chest, one becomes glass again, one is glass already.
    assert "767 " in (answer := run(server, "//frb Anna 20 10m")), answer
    server.wait_for("257 blocks stay", 5, start)
    corners = {(560, -57, 560): "glass", (575, -57, 560): "glass", (560, -57, 575): "air", (575, -57, 575): "air"}
    for at, block in corners.items():
        expect(server, at, block)
    expect(server, (574, -57, 574), "chest")
    assert "767 " in (answer := run(server, "//undo")), answer
    expect(server, (575, -57, 560), "gold_block")
    expect(server, (560, -57, 575), "stone")
    # What was undone is none, so everything but the chest goes.
    assert "1,023 " in (answer := run(server, "//frb * 20 10m")), answer
    expect(server, (560, -57, 560), "air")
    server.ask("//frb #import", "read anew")
    ben.leave()


def inventory(server, tester):
    """A survival player pays for blocks and gets back what was not placed or is undone, also after
    they have left and the server was started anew."""
    config = next(server.folder.glob("plugins/**/souledit/config.toml"))
    before = config.read_text()
    paying = re.sub(r"(\[inventory\](?:\n.*)*?\nenable = )false", r"\1true", before)
    paying = re.sub(r"(\[inventory\](?:\n.*)*?\nfree = \[)", r'\1"glass", ', paying)
    assert '"glass", ' in paying and paying.count("enable = true") > before.count("enable = true"), paying
    config.write_text(paying)
    server.ask("souledit reload", "up to date")
    server.ask("forceload add 848 848 863 863", "force load")
    server.ask("setblock 848 -40 848 chest", "Changed")
    server.ask("item replace block 848 -40 848 container.0 with diamond 5", "Replaced")
    player = server.join(tester, name="Buyer", op=False)
    server.say("gamemode survival Buyer")
    for node in ("selection.pos", "region.set", "history.undo", "history.redo", "clipboard.copy", "clipboard.paste"):
        server.ask(f"probe grant Buyer souledit.{node}", "granted")
    # What has a name of its own does not pay.
    for slot, item in (("hotbar.0", "stone 64"), ("inventory.5", "stone 64"), ("inventory.6", "stone[custom_name='Mine'] 64")):
        player.give(slot, item)
    player.go(850, -39, 850)

    def has(item, amount):
        """Fails unless the player has so many soon."""
        until = time.monotonic() + 5
        while True:
            answer = server.ask(f"clear Buyer {item} 0", "Found|No items")
            number = re.search(r"Found (\d+)", answer)
            found = int(number[1]) if number else 0
            if found == amount:
                return
            assert time.monotonic() < until, f"{found} {item} in place of {amount}"

    def tells(line, part):
        """Fails unless the player soon reads this after a line."""
        start = len(player.heard)
        player.slowly(line)
        until = time.monotonic() + 10
        while part not in (answer := " ".join(" ".join(words) for _, words in player.heard[start:])):
            assert time.monotonic() < until, answer
            time.sleep(0.05)
        # Whoever is no operator is kicked for more than ten lines in a row.
        time.sleep(0.8)

    player.slowly("//world overworld", "//pos1 848,-50,848", "//pos2 863,-50,857")
    tells("//set stone", "32 block.minecraft.stone")
    has("stone", 64)
    expect(server, (848, -50, 848), "stone")
    for line, left in (("//undo", 192), ("//redo", 64), ("//undo", 192), ("//redo", 64)):
        tells(line, "128 ")
        has("stone", left)

    time.sleep(1)
    player.give("hotbar.1", "chest 1")
    player.slowly("//pos1 848,-40,848", "//pos2 848,-40,848", "//copy", "//paste -o")
    has("chest", 1)
    server.ask("setblock 848 -40 848 air", "Changed")
    player.slowly("//paste -o")
    has("chest", 0)
    # It is paid for before it is placed.
    expect(server, (848, -40, 848), "chest")
    assert "diamond" not in (answer := content(server, (848, -40, 848))), answer
    player.slowly("//undo")
    has("chest", 1)

    player.slowly("//undo")
    has("stone", 192)

    # A preview shows what there are items for, and takes none.
    for node in ("brush.sphere", "brush.visualize"):
        server.ask(f"probe grant Buyer souledit.{node}", "granted")
    player.give("inventory.25", "gold_block 5")
    player.give("hotbar.7", "stick")
    time.sleep(1)
    player.slowly("slot 7", "look 0 60", "/brush sphere gold_block 2")
    start = len(player.heard)
    player.slowly("/visualize 1")
    glass = player.wait_for("block", start)[-1]
    player.slowly("/visualize 2")
    for seen, line, left in ((5, "use main", 0), (0, "//undo", 5), (5, "/brush none", 5)):
        time.sleep(1)
        start = len(player.heard)
        player.do(f"seen {glass}")
        assert (told := player.wait_for("seen", start)) == [str(seen)], f"{told} instead of {seen} before {line}"
        player.slowly(line)
        has("gold_block", left)

    time.sleep(2)
    # They leave while a long undo runs, so the items wait for them in their session.
    server.ask("forceload add 848 848 975 975", "force load")
    player.slowly("//pos1 848,0,848", "//pos2 975,90,975")
    tells("//set 9%stone,91%glass", "stone")
    has("stone", 64)
    player.do("//undo")
    time.sleep(0.15)
    player.leave()
    until = time.monotonic() + 20
    while not any('"owed"' in file.read_text() for file in config.parent.rglob("session.json")):
        assert time.monotonic() < until, "nothing is owed to the player who has left"
        time.sleep(0.2)
    server.stop()
    server.start()
    for _ in range(2):
        player = server.join(tester, name="Buyer", op=False)
        has("stone", 192)
        player.leave()
        time.sleep(1)
    config.write_text(before)
    server.ask("souledit reload", "up to date")


class Paying:
    """A player who is no operator and pays for blocks, on a server that forbids lava and water, until
    the end of a `with`. `inside` is an area that it keeps loaded."""

    def __init__(self, server, tester, name, inside, nodes):
        self.server, self.inside = server, inside
        self.config = next(server.folder.glob("plugins/**/souledit/config.toml"))
        self.before = self.config.read_text()
        paying = re.sub(r"(\[inventory\](?:\n.*)*?\nenable = )false", r"\1true", self.before)
        paying = re.sub(r"\ndisallowed = \[.*?\]", '\ndisallowed = ["lava", "water"]', paying)
        assert '["lava", "water"]' in paying and "enable = true" in paying, paying
        self.config.write_text(paying)
        server.ask("souledit reload", "up to date")
        x1, y1, z1, x2, y2, z2 = inside
        server.ask(f"forceload add {x1} {z1} {x2} {z2}", "force load")
        self.player = server.join(tester, name=name, op=False)
        server.say(f"gamemode survival {name}")
        for node in nodes:
            server.ask(f"probe grant {name} souledit.{node}", "granted")
        self.player.go(x1, y2, z1)

    def __enter__(self):
        return self

    def types(self, *lines):
        """Whoever is no operator is kicked for more than ten lines in a row."""
        for line in lines:
            each_done(self.player, line)
            time.sleep(0.9)

    def __exit__(self, *_):
        self.player.leave()
        self.server.ask("fill {} {} {} {} {} {} air".format(*self.inside), "filled")
        self.config.write_text(self.before)
        self.server.ask("souledit reload", "up to date")


def no_contents_twice(server, tester):
    """An undo never fills again what somebody who pays has emptied since."""
    nodes = ("selection.pos", "history.undo", "history.redo", "region.replace", "region.move")
    with Paying(server, tester, "Emptier", (880, -41, 847, 926, -38, 852), nodes) as paying:
        player, types = paying.player, paying.types
        # What holds something, looking north. All of it is taken out by hand after the edit.
        items = 'Items:[{Slot:0b,id:"minecraft:diamond",count:1}]'
        holders = [
            ("chest", items, "Items"), ("trapped_chest", items, "Items"), ("barrel", items, "Items"),
            ("hopper", items, "Items"), ("dispenser", items, "Items"), ("dropper", items, "Items"),
            ("furnace", items, "Items"), ("shulker_box", items, "Items"),
            ("decorated_pot", 'item:{id:"minecraft:diamond",count:1}', "item"),
            ("chiseled_bookshelf", items.replace("diamond", "book"), "Items"),
            ("campfire", items.replace("diamond", "potato") + ",CookingTotalTimes:[I;99999,0,0,0]", "Items"),
            ("lectern", 'Book:{id:"minecraft:writable_book",count:1}', "Book"),
            ("copper_chest", items, "Items"),
        ]
        places = [(880 + 2 * number, -40, 848) for number in range(len(holders))]
        for (x, y, z), (block, data, _) in zip(places, holders):
            server.ask(f"setblock {x} {y} {z} {block}[facing=north]{{{data}}}", "Changed")
        last = places[-1][0]
        player.give("hotbar.0", "waxed_copper_chest 1")
        types("//pos1 880,-40,848", f"//pos2 {last},-40,848", "//replace !air ^[facing=south]")
        types(f"//pos1 {last},-40,848", "//replace copper_chest waxed_copper_chest")
        expect(server, places[-1], "waxed_copper_chest")

        def holds(at, key):
            answer = server.ask(f"data get block {at[0]} {at[1]} {at[2]} {key}", "block data|No elements|Found no")
            return "minecraft:" in answer.split("data: ")[-1] and "block data" in answer

        for at, (block, _, key) in zip(places, holders):
            if block != "copper_chest":
                expect(server, at, f"{block}[facing=south]")
            assert holds(at, key), f"{block} is empty after it was turned"
            server.ask(f"data remove block {at[0]} {at[1]} {at[2]} {key}", "Modified")
        for line in ("//undo", "//redo", "//undo"):
            types(line, line)
            twice = [block for at, (block, _, key) in zip(places, holders) if holds(at, key)]
            assert not twice, f"{line} fills {twice} again"
        for at, (block, _, _) in zip(places, holders):
            expect(server, at, f"{block}[facing=north]")

        # The same with what stands and hangs around, moved together with its blocks.
        server.ask(f"summon chest_minecart 912.5 -40 848.5 {{Tags:[moved],NoGravity:1b,{items}}}", "Summoned")
        server.ask("setblock 912 -40 851 stone", "Changed")
        server.ask('summon item_frame 912 -40 850 {Tags:[moved],Facing:2b,Item:{id:"minecraft:diamond",count:1}}', "Summoned")
        types("//pos1 910,-41,847", "//pos2 914,-38,851", "//move -e 8 east")
        for kind, x in (("chest_minecart", 920.5), ("item_frame", 920.5)):
            server.ask(f"execute positioned {x} -40 849 if entity @e[type={kind},tag=moved,distance=..3]", "Test passed")
        server.ask("data remove entity @e[type=chest_minecart,tag=moved,limit=1] Items", "Modified")
        server.ask("data remove entity @e[type=item_frame,tag=moved,limit=1] Item", "Modified")
        types("//undo")
        for kind, key in (("chest_minecart", "Items"), ("item_frame", "Item")):
            server.ask(f"execute positioned 912.5 -40 849 if entity @e[type={kind},tag=moved,distance=..3]", "Test passed")
            answer = server.ask(f"data get entity @e[type={kind},tag=moved,limit=1] {key}", "entity data|No elements|Found no")
            assert "diamond" not in answer, f"//undo fills the {kind} again"
        server.ask("kill @e[tag=moved]", "Killed")
        types("//redo", "//undo")
        server.ask("execute if entity @e[tag=moved]", "Test failed")


def forbidden_anywhere(server, tester):
    """A forbidden block gets into the world by no command, but an undo brings it back."""
    nodes = ("selection.pos", "history.undo", "history.redo", "region.set", "region.stack", "clipboard.copy", "clipboard.paste")
    with Paying(server, tester, "Smuggler", (928, -41, 847, 945, -38, 864), nodes) as paying:
        player, types = paying.player, paying.types
        # Lava is free, but nobody may place it.
        server.ask("fill 928 -41 847 945 -41 864 stone", "filled")
        server.ask("setblock 930 -40 848 lava", "Changed")
        types("//pos1 930,-40,848", "//pos2 930,-40,848", "//copy", "//stack 1 east")
        types("//pos1 934,-40,860", "//pos2 936,-40,862")
        start = len(player.heard)
        types("//set #clipboard")
        hears(player, start, "9 block.minecraft.lava")
        player.go(940, -39, 850)
        types("//paste")
        # As far from the player as it was when they copied it.
        for at in ((931, -40, 848), (934, -40, 860), (936, -40, 862), (942, -41, 851)):
            assert not server.is_block(at, "lava[level=0]"), f"lava at {at}"
        types("//pos1 930,-40,848", "//pos2 930,-40,848", "//set air", "//undo")
        expect(server, (930, -40, 848), "lava")

        # Water does not hide in other blocks either.
        server.ask("setblock 930 -40 852 oak_slab[waterlogged=true]", "Changed")
        player.give("hotbar.0", "oak_slab 1")
        types("//pos1 930,-40,852", "//pos2 930,-40,852", "//copy")
        player.go(940, -39, 856)
        start = len(player.heard)
        types("//paste")
        hears(player, start, "1 block.minecraft.water")
        expect(server, (930, -40, 858), "oak_slab[waterlogged=false]")


def no_refund_lost(server, tester):
    """What an undo gives back reaches somebody who dies meanwhile."""
    nodes = ("selection.pos", "history.undo", "region.set")
    with Paying(server, tester, "Mortal", (896, -41, 880, 911, -38, 895), nodes) as paying:
        player, types = paying.player, paying.types

        def held():
            answer = server.ask("clear Mortal stone_bricks 0", "Found|No items")
            number = re.search(r"Found (\d+)", answer)
            return int(number[1]) if number else 0

        # They die at every moment of an undo.
        server.ask("forceload add 905 850", "force load")
        server.ask("setblock 905 -45 850 bedrock", "Changed")
        server.ask("spawnpoint Mortal 905 -44 850", "spawn point")
        for delay in (0.1, 0.13, 0.16, 0.19, 0.22, 0.25):
            server.say("clear Mortal")
            server.say("kill @e[type=item]")
            for slot in range(9):
                player.give(f"hotbar.{slot}", "stone_bricks 64")
            types("//pos1 898,-41,882", "//pos2 909,-38,893")
            types("//set stone_bricks")
            assert held() == 0, "576 are not enough"
            player.do("//undo")
            time.sleep(delay)
            server.ask("kill Mortal", "Killed")
            time.sleep(0.6)
            start = len(player.heard)
            player.do("respawn")
            player.wait_for("at", start)
            until = time.monotonic() + 8
            while (there := held()) < 576:
                assert time.monotonic() < until, f"{there} of 576 left, dead after {delay} s"
                server.say("execute as @e[type=item] run tp @s Mortal")
                time.sleep(0.3)
            assert there == 576, f"{there} in place of 576"
            expect(server, (898, -41, 882), "air")

        # Who leaves while they are dead gets it only after the respawn, too.
        server.say("clear Mortal")
        for slot in range(9):
            player.give(f"hotbar.{slot}", "stone_bricks 64")
        types("//set stone_bricks")
        server.ask("kill Mortal", "Killed")
        time.sleep(0.6)
        types("//undo")
        player.leave()
        player = paying.player = server.join(tester, name="Mortal", op=False)
        time.sleep(1.5)
        assert held() == 0, "a dead player has got items"
        player.do("respawn")
        until = time.monotonic() + 8
        while held() < 576:
            assert time.monotonic() < until, f"{held()} of 576 after a new start of the game"
            time.sleep(0.3)


# In any order and on any server: each selects what it needs and leaves nothing behind. The longest
# come first, because servers side by side share them out.
CHECKS = [
    ("edits in three worlds at once with more chunks than the server keeps for a plugin", three_worlds),
    ("/visualize for one of two players", previews),
    ("paying for blocks from the inventory", inventory),
    ("nothing twice by an undo of somebody who pays", no_contents_twice),
    ("blocks that are forbidden", forbidden_anywhere),
    ("no refund lost by dying", no_refund_lost),
    ("//set, //undo, //redo and //replace from the console", edit_from_console),
    ("the status while an edit runs", status),
    ("sphere, cylinder, smooth, mask and undo of brushes", brushes),
    ("copy, turn, paste, cut and undo of a full chest", chests),
    ("cut, paste, move and undo of full chest and hopper minecarts and chest boats", container_vehicles),
    ("the clipboard brush", clipboard_brush),
    ("hand, offhand, slots and pos1 in patterns and masks", blocks_of_the_player),
    ("//gmask with a command, a brush and //paste, //gsmask, //history and /patterns", global_masks),
    ("//gtransform for commands and brushes, /transform", transforms),
    ("whole builds with #fullcopy", whole_builds),
    ("noise, colours, light, slope and other rare patterns and masks", rare_patterns),
    ("biomes and chunks from the console", biomes),
    ("removing mobs and things, and bringing them back", entities),
    ("counting and trimming", reading),
    ("the utility commands and their undo", utility),
    ("clicks of the other hand", off_hand),
    ("schematics on the mouse wheel and brushes for everybody", chosen_schematics),
    ("a player without rights", without_rights),
    ("limits of two groups", limit_groups),
    ("defaults of commands from the settings", defaults),
    ("tools", tools),
    ("the client mod for outlines", client_mod),
    ("the super pickaxe", pickaxe),
    ("/thru and /jumpto", walls),
    ("/up, /ceil, /ascend, /descend and /unstuck", heights),
    ("selections read and set by another plugin", other_plugins),
    ("placeholders, ours and those of another plugin", placeholders),
    ("shapes, formulas, plants and ores", generation),
    ("schematics of older versions of the game", older_files),
    ("schematics from before 1.13", files_with_numbers),
    ("the contents of schematics from 1.9 to 1.11", contents_before_1_12),
    ("a selection back out of backups", snapshots),
    ("a selection back out of backups of 1.2 to 1.12", snapshots_with_numbers),
    ("a file of Litematica", litematica),
    ("who has changed a block, and a rollback after a restart", rollback),
    ("one permission for builders", builders),
    ("deleting chunks and bringing them back", deleted_chunks),
    ("blocks that react to an edit when asked", updates),
    ("tags of data packs that are reloaded", reloaded_tags),
    ("the history of worlds with the same name", same_name),
    # The last one, because what the console has chosen before is gone afterwards.
    ("switching the plugin off in the middle of an edit and a save", switched_off),
]

# Checks that wait for a fix in Soulshale, and for which one. `server.py test` names them; once it is
# there they move up to CHECKS.
WAITING = []

# Runs: each gets a `Bench` (bench.py) and calls `bench.record(target, what, value)`.

# 10 million blocks in 256 chunks and 100 million in 1225, in the air above the sections with grass.
SMALL = ((64, -48, 0), (319, 104, 255))
LARGE = ((64, -48, 0), (623, 271, 559))
MILLION = 1e6


def on_the_ground(area):
    """The same area 12 blocks lower, so that it lies on the grass."""
    return tuple((x, y - 12, z) for x, y, z in area)


def select(server, area, more=0):
    """Loads an area, with so many blocks `more` to the east, and selects it."""
    (x1, y1, z1), (x2, y2, z2) = area
    x2 += more
    for x in range(x1, x2, 256):
        for z in range(z1, z2, 256):
            to = f"{min(x + 255, x2)} {min(z + 255, z2)}"
            server.ask(f"forceload add {x} {z} {to}", "force load", 60)
    for line in ("//world overworld", f"//pos1 {x1},{y1},{z1}", f"//pos2 {x2 - more},{y2},{z2}"):
        server.say(line)
    server.ask("//size", "[Bb]locks|[Vv]olume")


def huge(bench, area, speed, tick, memory):
    """Stone to andesite changes no light, air to stone does. The light of the last edit is still to
    be computed when the server has to stop."""
    million = "10" if area is SMALL else "100"
    undone = "T6" if area is SMALL else "T6 (T2)"
    for solid, steps in (
        (True, [(speed, "light stays", "//set andesite"), (undone, "undo, light stays", "//undo")]),
        (False, [(speed, "with changing light", "//set stone")]),
    ):
        server = bench.server(probe=True, solid=solid)
        select(server, area)
        server.settle()
        idle = server.measure(lambda: time.sleep(3))
        for target, name, command in steps:
            edit = server.measure(lambda: run(server, command), wait=solid)
            seconds = float(re.search(CHANGED, edit.answer)[2])
            bench.record(target, f"{name}: time", seconds)
            bench.record(target, f"{name}: processor", edit.cpu)
            bench.record(tick, f"{name}: average above idle", edit.tick_mean - idle.tick_mean)
            bench.record(tick, f"{name}: p95", edit.tick_p95)
            bench.record(tick, f"{name}: longest", edit.tick_max)
            bench.record(tick, f"{name}: longest on the processor", edit.work_max)
            bench.record(memory, f"{name}: peak above before", edit.peak)
        if solid:
            bench.discard()
    bench.stop(f"right after {million} million")


def ten_million(bench):
    huge(bench, SMALL, "T1", "T3", "T7")


def hundred_million(bench):
    huge(bench, LARGE, "T2", "T3 (T2)", "T7b")


def not_loaded(bench):
    """T7b: 100 and 200 million blocks in chunks that exist but are not loaded."""
    (x1, y1, z1), (x2, y2, z2) = LARGE
    for name, area in (("100", LARGE), ("200", ((x1, y1, z1), (2 * x2 - x1 + 1, y2, z2)))):
        server = bench.server(probe=True, solid=True)
        select(server, area)
        server.ask("forceload remove all", "force load")
        # The server lets go of chunks some seconds after the last use.
        time.sleep(10)
        server.settle()
        edit = server.measure(lambda: run(server, "//set andesite"))
        count, seconds = re.search(CHANGED, edit.answer).groups()
        assert int(count.replace(",", "")) >= int(name) * MILLION, edit.answer
        bench.record("T7b", f"{name} million, not loaded: peak above before", edit.peak)
        bench.record("T7b", f"{name} million, not loaded: time", float(seconds))
        bench.record("T7b", f"{name} million, not loaded: p95", edit.tick_p95)
        bench.discard()


def covered_grass(bench):
    """T1 where something else changes the blocks: grass under stone turns to dirt meanwhile, so the
    engine has to correct its history."""
    server = bench.server(probe=True)
    select(server, on_the_ground(SMALL))
    run(server, "//set stone")
    server.settle()
    for name, command in (("light stays", "//set andesite"), ("undo, light stays", "//undo")):
        edit = server.measure(lambda: run(server, command))
        bench.record("T1 (grass)", f"{name}: time", float(re.search(CHANGED, edit.answer)[2]))
    bench.stop("after covered grass")


MATERIALS = ["white", "orange", "magenta", "yellow", "lime", "pink", "cyan", "purple", "blue"]
ITEMS = "stick bone feather string flint leather paper book clay_ball".split()


def artist(server, tester, name, at, look, brush):
    """A player with nine brushes that differ only in the colour, so that an answer tells which
    click it belongs to. They aim at bedrock through everything else and leave it. Knows the number
    of each colour as the client gets it."""
    player = server.join(tester, name)
    server.say(f"gamemode creative {name}")
    player.go(*at)
    player.do(f"look {look}")
    x, y, z = (int(c // 1) for c in at)
    player.states = []
    for slot, (item, colour) in enumerate(zip(ITEMS, MATERIALS)):
        player.give(f"hotbar.{slot}", item)
        brush_now = f"/brush {brush.format(f'{colour}_concrete')}"
        player.slowly(f"slot {slot}", brush_now, "/tracemask bedrock", "/mask !bedrock")
        start = len(player.heard)
        server.say(f"setblock {x} {y + 3} {z} {colour}_concrete")
        player.states.append(player.wait_for("block", start)[3])
    server.say(f"setblock {x} {y + 3} {z} air")
    time.sleep(1)
    return player


def click(player, done):
    """Clicks about every five ticks, at any point of a tick, until `done(number of clicks)`."""
    number = 0
    while not done(number):
        slot = number % len(ITEMS)
        player.do(f"slot {slot}", "use main")
        number += 1
        time.sleep(random.uniform(0.2, 0.3))
    time.sleep(2)


def waits(player, server):
    """For every click the time until its last block was there, in ms and in ticks; None if it
    never came. What a later brush has covered in the same tick was done by then too."""
    clicks, seen = [], {}
    slot = None
    for at, words in player.heard:
        if words[:2] == ["sent", "slot"]:
            slot = int(words[2])
        elif words[:2] == ["sent", "use"]:
            clicks.append((at, slot))
        elif words[0] in ("blocks", "block") and words[-1] in player.states:
            slot_seen = player.states.index(words[-1])
            of = max((n for n, (_, s) in enumerate(clicks) if s == slot_seen), default=None)
            if of is not None:
                seen[of] = at
    starts = [start for start, *_ in server.ticks(clicks[0][0] - 1, clicks[-1][0] + 60)]
    found, covered = [], None
    for number in reversed(range(len(clicks))):
        at = clicks[number][0]
        # Its own blocks, or those of a later click where they came first.
        covered = min((t for t in (seen.get(number), covered) if t), default=None)
        if covered is None:
            found.append(None)
        else:
            found.append(((covered - at) * 1000, sum(at < start <= covered for start in starts)))
    return found[::-1]


def record_waits(bench, target, name, found):
    ms = sorted(w[0] for w in found if w)
    ticks = sorted(w[1] for w in found if w)
    bench.record(target, f"{name}: median", share(ms, 0.5))
    bench.record(target, f"{name}: p95", share(ms, 0.95))
    bench.record(target, f"{name}: longest", ms[-1])
    bench.record(target, f"{name}: ticks, p95", share(ticks, 0.95))
    bench.record(target, f"{name}: ticks, p99", share(ticks, 0.99))
    bench.record(target, f"{name}: ticks, most", ticks[-1])
    bench.record(target, f"{name}: clicks without an answer", found.count(None))


def brushes_alone(bench):
    """T4: brushes around a block of bedrock in the air that they do not change."""
    server = bench.server(probe=True)
    server.ask("forceload add -32 -32 47 47", "force load")
    time.sleep(1)
    server.ask("setblock 0 0 24 bedrock", "Changed")
    # The box of the largest is just what still counts as a brush: 29,791 blocks.
    for radius in (5, 15):
        brush = f"sphere {{}} {radius}"
        player = artist(server, bench.tester, f"Radius{radius}", (0.5, -1, 0.5), "0 0", brush)
        player.heard.clear()
        click(player, lambda number: number == 60)
        record_waits(bench, "T4", f"radius {radius}", waits(player, server))
        player.leave()
    bench.stop("after brushes")


def brushes_beside(bench):
    """T5: one player clicks next to the huge edit, one in the middle of it, where its front
    passes. Both on the ground, so that the edit does not remove what they aim at."""
    server = bench.server(probe=True)
    select(server, on_the_ground(LARGE))
    server.settle()
    beside = artist(server, bench.tester, "Beside", (0.5, -45, 280.5), "0 90", "sphere {} 15")
    front = artist(server, bench.tester, "Front", (340.5, -45, 280.5), "0 90", "sphere {} 15")
    server.settle()
    start = len(server.lines)
    server.say("//set stone")

    def over(_):
        ended = rf"{CHANGED}|edit has stopped"
        return any(re.search(ended, line) for line in server.lines[start:])

    for player in (beside, front):
        player.heard.clear()
    threads = [Thread(target=click, args=(player, over)) for player in (beside, front)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    record_waits(bench, "T5", "beside", waits(beside, server))
    found = waits(front, server)
    record_waits(bench, "T5 (front)", "at the front", found)
    slow = sum(1 for w in found if not w or w[1] > 3)
    bench.record("T5 (front)", "at the front: clicks above 3 ticks", slow)
    beside.leave()
    front.leave()
    bench.discard()


def idle(bench):
    """T7c and T8: the memory more than without the plugin, and what it does while a player with a
    brush in the hand stands still."""
    memory = {}
    for package in (None, bench.package):
        server = bench.server(package=package)
        server.settle()
        time.sleep(3)
        memory[package] = server.memory_mb("RssAnon")
        if package is None:
            bench.discard()
    bench.record("T7c", "memory above a server without it", memory[bench.package] - memory[None])
    player = builder(server, bench.tester)
    player.slowly("/brush sphere stone 2", "use main")
    # Its session is saved five seconds later.
    time.sleep(7)
    server.ask("soulshale profile 10", "profile-", 30)
    report = max((server.folder / "profiles").iterdir()).read_text()
    own = re.search(rf"([\d.]+) ms/tick +[\d.]+ % +(\d+) +{NAME}\b", report)
    bench.record("T8", "own time per tick", float(own[1]) if own else 0)
    bench.record("T8", "calls in 200 ticks", int(own[2]) if own else 0)
    player.leave()
    bench.discard()


def network(bench):
    """T9: what a player in the middle of 10 million blocks gets."""
    server = bench.server()
    select(server, SMALL)
    player = server.join(bench.tester)
    server.say("gamemode creative Tester")
    player.go(192.5, 100, 128.5)
    time.sleep(5)
    server.settle()
    for name, command in (
        ("with changing light", "//set stone"),
        ("light stays", "//set andesite"),
        ("mixed blocks", "//set 50%stone,50%andesite"),
    ):
        before = player.bytes()
        answer = run(server, command)
        server.settle()
        time.sleep(2)
        blocks = int(re.search(CHANGED, answer)[1].replace(",", ""))
        sent = player.bytes() - before
        bench.record("T9", f"{name}: sent", sent / MILLION)
        bench.record("T9", f"{name}: bytes per block", sent / blocks)
    player.leave()
    bench.discard()


def schematics(bench):
    """A building of 10 million mixed blocks into a file, back into the clipboard and into the
    world."""
    server = bench.server(probe=True, solid=True)
    select(server, SMALL)
    run(server, "//set stone,dirt,oak_planks,andesite,diorite")
    server.ask("//placement pos1", "position")
    done = r"in your clipboard|is saved"
    server.ask("//copy", done, 300)

    def seconds(command):
        start = time.monotonic()
        server.ask(command, f"{done}|{CHANGED}", 300)
        return time.monotonic() - start

    server.settle()
    bench.record("schematic", "without: longest", server.measure(lambda: time.sleep(3)).tick_max)
    for command in ("/schem save big -f", "/schem load big", "//paste -o"):
        server.settle()
        edit = server.measure(lambda: seconds(command))
        bench.record("schematic", f"{command}: time", edit.answer)
        bench.record("schematic", f"{command}: longest", edit.tick_max)
        bench.record("schematic", f"{command}: longest on the processor", edit.work_max)
        bench.record("schematic", f"{command}: peak above before", edit.peak)
    bench.discard()


def wide_edits(bench, name, settings=None):
    """T1 and T6, and a move over itself, which keeps old content until it is read."""
    server = bench.server(probe=True, settings=settings, solid=True)
    select(server, SMALL, more=48)
    for command in ("//set andesite", "//undo", "//redo", "//move 40 east stone"):
        server.settle()
        edit = server.measure(lambda: run(server, command))
        bench.record("bounds", f"{name}{command}: time", float(re.search(CHANGED, edit.answer)[2]))
        bench.record("bounds", f"{name}{command}: peak above before", edit.peak)
    bench.discard()


def memory_bounds(bench):
    for megabytes in (32, 64, 128, 256, 512):
        wide_edits(bench, f"{megabytes} MiB, ", {"engine.memory-mb": megabytes})


def engine_bounds(bench):
    """For packages with another read-ahead or number of chunks in work (engine/budget.rs and
    engine/running.rs), passed as --package."""
    wide_edits(bench, "")


RUNS = {
    "ten-million": ten_million,
    "hundred-million": hundred_million,
    "not-loaded": not_loaded,
    "covered-grass": covered_grass,
    "brushes": brushes_alone,
    "brushes-beside": brushes_beside,
    "idle": idle,
    "network": network,
    "schematics": schematics,
    "memory-bounds": memory_bounds,
    "engine-bounds": engine_bounds,
}

# The binding values of section 9.2. The key begins like the names above; the rest is only recorded.
TARGETS = {
    ("T1", "time"): 5,
    ("T1 (grass)", "time"): 5,
    ("T2", "time"): 45,
    ("T3", "average above idle"): 14,
    ("T3", "p95"): 40,
    ("T3", "longest on the processor"): 50,
    ("T3 (T2)", "average above idle"): 14,
    ("T3 (T2)", "p95"): 40,
    ("T3 (T2)", "longest on the processor"): 50,
    ("T4", "ticks, most"): 2,
    ("T5", "ticks, p95"): 2,
    ("T5", "ticks, p99"): 3,
    ("T5 (front)", "ticks, p95"): 2,
    ("T6", "time"): 5,
    ("T6 (T2)", "time"): 45,
    ("T7", "peak above before"): 64,
    ("T7b", "peak above before"): 128,
    ("T7c", "memory above a server without it"): 8,
    ("T8", "calls in 200 ticks"): 0,
}
UNITS = {
    "time": "s",
    "processor": "s",
    "average above idle": "ms",
    "tick without an edit: average": "ms",
    "p95": "ms",
    "median": "ms",
    "longest": "ms",
    "longest on the processor": "ms",
    "peak above before": "MiB",
    "sent": "MB",
    "ticks, p95": "",
    "memory above a server without it": "MiB",
    "own time per tick": "ms",
}
# Depend on the write path of Soulshale and are measured again when whole sections are swapped.
PROVISIONAL = ("T1", "T1 (grass)", "T2", "T3", "T3 (T2)", "T6", "T6 (T2)", "T7", "T7b", "T9", "T10", "bounds")

# Scenarios that wait for a feature, by work package.
OPEN = [
    ("bounds", "//deform over tens of millions of blocks", "13"),
]
