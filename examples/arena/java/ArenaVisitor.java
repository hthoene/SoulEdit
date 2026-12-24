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
