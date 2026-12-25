package souledit.example;

import java.util.List;
import java.util.UUID;
import org.bukkit.command.Command;
import org.bukkit.command.CommandSender;
import org.bukkit.plugin.java.JavaPlugin;
import org.openbukkit.apis.Data;
import org.openbukkit.apis.PluginApi;
import org.openbukkit.apis.PluginApis;
import org.openbukkit.apis.PluginCallException;

/**
 * Uses SoulEdit from Java: the fields are those of {@code docs/api.md}. {@code /visit
 * fill|undo|state|check|wrong|load|paste [pattern or file]} does one thing and logs what came of it;
 * {@code chosen|back|choose <uuid> [sphere|fuzzy|area|nothing]} is about what a player has selected.
 */
public final class ArenaVisitor extends JavaPlugin {
    private static final String ARENA = "cuboid minecraft:overworld 0,90,0 15,99,15";
    private PluginApi soulEdit;
    private UUID last = UUID.randomUUID();

    @Override
    public void onEnable() {
        PluginApis apis = PluginApis.of(this);
        soulEdit = apis.find("souledit", 1, 1);
        // Two patterns and a brush for everybody who edits. Arena has the first names as well.
        apis.offer(apis.id() + ":souledit", 1, 0)
                .open("describe", call -> new Data().with("patterns", List.of(
                        pattern("checker", "Nothing but the first block of what is there."),
                        pattern("mirror", "What is there, upside down in each section.")))
                        .with("brushes", List.of(pattern("tower", "Three blocks of glass.").with("size", 2.0))))
                .open("check", call -> new Data())
                .open("pattern.fill", call -> new Data().with("section", turned(call.request())))
                // A click waits for this one, but no tick of a world does.
                .open("brush.use", call -> new Data().with("edit", tower(call.request())))
                .register();
        apis.on("souledit:done", event -> say("the end: " + event.data()));
        apis.on("souledit:selection", event -> {
            Data now = event.data();
            Object selection = now.fields().get("selection");
            say("hears: " + (selection instanceof Data one ? one.text("kind") : "nothing") + " of "
                    + now.uuid("player") + ", " + now.fields().get("bounds") + ", by " + now.fields().get("by"));
        });
    }

    @Override
    public boolean onCommand(CommandSender sender, Command command, String label, String[] words) {
        String deed = words.length > 0 ? words[0] : "fill";
        String pattern = words.length > 1 ? words[1] : "stone";
        try {
            say(deed + ": " + switch (deed) {
                case "undo" -> answer("edit.undo", order().with("edit", last));
                case "state" -> answer("edit.get", new Data().with("id", last));
                case "check" -> answer("text.check", new Data().with("kind", "pattern").with("text", pattern));
                case "load" -> answer("clipboard.load", order().with("name", "java").with("file", pattern));
                case "paste" -> answer("edit.start", order().with("do", "paste").with("clipboard", "java")
                        .with("world", "minecraft:overworld").with("at", List.of(0, 90, 0)).with("turn", 90));
                case "chosen" -> answer("selection.get", new Data().with("player", pattern));
                // What the one answers, the other takes.
                case "back" -> answer("selection.set", new Data().with("player", pattern).with("selection",
                        soulEdit.call("selection.get", new Data().with("player", pattern)).data("selection")));
                case "choose" -> answer("selection.set", select(pattern, words[2]));
                case "wrong" -> answer("edit.start", fill(pattern).with("colour", "red"));
                default -> {
                    last = UUID.randomUUID();
                    yield answer("edit.start", fill(pattern).with("id", last));
                }
            });
        } catch (PluginCallException failed) {
            say(deed + ": " + failed.code() + ", " + failed.getMessage());
        }
        return true;
    }

    /** A selection for a player: an area as text, a selection of any kind, or nothing. */
    private static Data select(String player, String kind) {
        Data wanted = new Data().with("player", player);
        return switch (kind) {
            case "nothing" -> wanted;
            case "area" -> wanted.with("area", ARENA);
            default -> wanted.with("selection", new Data().with("kind", kind)
                    .with("within", List.of(List.of(1, 70, 1), List.of(9, 78, 9))));
        };
    }

    private static Data pattern(String name, String help) {
        return new Data().with("name", name).with("help", help);
    }

    /** The new blocks of a section: two bytes for each, the lowest layer first. */
    private static Data turned(Data asked) {
        Data section = asked.data("section");
        byte[] old = (byte[]) section.get("blocks");
        List<?> palette = (List<?>) section.get("palette");
        boolean isUniform = old == null || asked.text("name").equals("checker");
        if (isUniform) {
            return new Data().with("palette", palette.subList(0, 1));
        }
        byte[] turned = new byte[old.length];
        int layer = 2 * 16 * 16;
        for (int from = 0; from < old.length; from += layer) {
            System.arraycopy(old, from, turned, old.length - layer - from, layer);
        }
        return new Data().with("palette", palette).with("blocks", turned);
    }

    /** What a click does: an edit as in {@code edit.start}, for the player who has clicked. */
    private static Data tower(Data used) {
        List<?> at = (List<?>) used.get("at");
        long y = ((Number) at.get(1)).longValue();
        String area = "cuboid " + used.text("world") + " " + at.get(0) + "," + (y + 1) + "," + at.get(2)
                + " " + at.get(0) + "," + (y + 3) + "," + at.get(2);
        return order().with("do", "set").with("area", area).with("pattern", "glass");
    }

    private static Data order() {
        return new Data().with("id", UUID.randomUUID());
    }

    private static Data fill(String pattern) {
        return order().with("do", "set").with("area", ARENA).with("pattern", pattern);
    }

    private String answer(String function, Data request) {
        return String.valueOf(soulEdit.call(function, request));
    }

    private void say(String text) {
        getLogger().info("visit " + text);
    }
}
