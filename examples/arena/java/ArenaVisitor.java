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
 * fill|undo|state|check|wrong|load|paste [pattern or file]} does one thing and logs what came of it.
 */
public final class ArenaVisitor extends JavaPlugin {
    private static final String ARENA = "cuboid minecraft:overworld 0,90,0 15,99,15";
    private PluginApi soulEdit;
    private UUID last = UUID.randomUUID();

    @Override
    public void onEnable() {
        PluginApis apis = PluginApis.of(this);
        soulEdit = apis.find("souledit", 1);
        // Two patterns for everybody who edits. Arena has the first name as well.
        apis.offer(apis.id() + ":souledit", 1, 0)
                .open("describe", call -> new Data().with("patterns", List.of(
                        pattern("checker", "Nothing but the first block of what is there."),
                        pattern("mirror", "What is there, upside down in each section."))))
                .open("check", call -> new Data())
                .open("pattern.fill", call -> new Data().with("section", turned(call.request())))
                .register();
        apis.on("souledit:done", event -> say("the end: " + event.data()));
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
