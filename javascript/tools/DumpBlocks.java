package mapart;

import java.lang.reflect.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

/**
 * Asks an unpacked Minecraft server jar for the map color and physics of every block state.
 * Uses reflection only, so one program reads both unobfuscated (26.x) and obfuscated (1.21.x, needs mappings.txt) jars.
 * Usage: java -cp <classes>;<server jar>;<libraries> DumpBlocks <out.json> [mappings.txt]
 */
public class DumpBlocks {
    static final Map<String, String> classes = new HashMap<>();              // real name -> name in jar
    static final Map<String, Map<String, String>> members = new HashMap<>(); // real class -> "name" or "name/argc" -> name in jar

    static void loadMappings(Path file) throws Exception {
        String current = null;
        for (String line : Files.readAllLines(file)) {
            if (line.startsWith("#") || line.isBlank()) continue;
            String[] sides = line.trim().split(" -> ");
            if (!line.startsWith(" ")) {
                current = sides[0];
                classes.put(current, sides[1].replace(":", ""));
                continue;
            }
            String sig = sides[0].substring(sides[0].lastIndexOf(' ') + 1);
            int paren = sig.indexOf('(');
            String key = sig;
            if (paren >= 0) {
                String args = sig.substring(paren + 1, sig.length() - 1);
                key = sig.substring(0, paren) + "/" + (args.isEmpty() ? 0 : args.split(",").length);
            }
            members.computeIfAbsent(current, k -> new HashMap<>()).putIfAbsent(key, sides[1]);
        }
    }

    static Class<?> cls(String name) throws Exception {
        return Class.forName(classes.getOrDefault("net.minecraft." + name, "net.minecraft." + name));
    }

    static Object field(String owner, String name, Object target) throws Exception {
        String real = members.getOrDefault("net.minecraft." + owner, Map.of()).getOrDefault(name, name);
        Field f = cls(owner).getDeclaredField(real);
        f.setAccessible(true);
        return f.get(target);
    }

    static Object call(String owner, String name, Object target, Object... args) throws Exception {
        String real = members.getOrDefault("net.minecraft." + owner, Map.of()).getOrDefault(name + "/" + args.length, name);
        for (Method m : cls(owner).getDeclaredMethods()) {
            if (!m.getName().equals(real) || m.getParameterCount() != args.length || m.isBridge()) continue;
            if (Modifier.isStatic(m.getModifiers()) != (target == null)) continue;
            boolean fits = true;
            Class<?>[] types = m.getParameterTypes();
            for (int i = 0; i < args.length; i++) fits &= types[i].isPrimitive() || types[i].isInstance(args[i]);
            if (!fits) continue;
            m.setAccessible(true);
            return m.invoke(target, args);
        }
        throw new NoSuchMethodException(owner + "." + name + "/" + args.length);
    }

    /** A pretend world: air everywhere, optionally with one block state filling everything below y=0. */
    static Object world(Object air, Object below) throws Exception {
        Class<?> state = cls("world.level.block.state.BlockState"), fluid = cls("world.level.material.FluidState");
        Object noFluid = call(BASE, "getFluidState", air);
        return Proxy.newProxyInstance(DumpBlocks.class.getClassLoader(), new Class<?>[]{cls("world.level.LevelReader")}, (p, m, a) -> {
            Class<?> r = m.getReturnType();
            if (r == state) return below != null && a != null && (int) call("core.Vec3i", "getY", a[0]) < 0 ? below : air;
            if (r == fluid) return noFluid;
            if (m.isDefault()) return InvocationHandler.invokeDefault(p, m, a);
            if (r == boolean.class) return false;
            if (r == int.class) return 0;
            if (r == float.class) return 0f;
            return null;
        });
    }

    static final String BASE = "world.level.block.state.BlockBehaviour$BlockStateBase";

    static String canSurvive(Object state, Object world, Object pos) {
        try {
            return String.valueOf(call(BASE, "canSurvive", state, world, pos));
        } catch (Throwable t) {
            return "null";
        }
    }

    public static void main(String[] argv) throws Exception {
        if (argv.length > 1) loadMappings(Path.of(argv[1]));
        call("SharedConstants", "tryDetectVersion", null);
        call("server.Bootstrap", "bootStrap", null);

        Object blocks = field("core.registries.BuiltInRegistries", "BLOCK", null);
        Object items = field("core.registries.BuiltInRegistries", "ITEM", null);
        Object empty = field("world.level.EmptyBlockGetter", "INSTANCE", null);
        Object zero = field("core.BlockPos", "ZERO", null);
        Object up = field("core.Direction", "UP", null);
        Class<?> falling = cls("world.level.block.Fallable");

        Map<String, Object> byId = new TreeMap<>();
        for (Object b : (Iterable<?>) blocks) byId.put(call("core.Registry", "getKey", blocks, b).toString().replace("minecraft:", ""), b);
        Object air = call("world.level.block.Block", "defaultBlockState", byId.get("air"));
        Object cobble = call("world.level.block.Block", "defaultBlockState", byId.get("cobblestone"));
        Object emptyWorld = world(air, null), cobbleWorld = world(air, cobble);

        StringBuilder out = new StringBuilder("{\"colors\":[");
        Object[] palette = (Object[]) field("world.level.material.MapColor", "MATERIAL_COLORS", null);
        for (int i = 0; i < palette.length && palette[i] != null; i++)
            out.append(i > 0 ? "," : "").append(field("world.level.material.MapColor", "col", palette[i]));
        out.append("],\n\"blocks\":{\n");

        boolean first = true;
        for (var e : byId.entrySet()) {
            Object block = e.getValue();
            Object def = call("world.level.block.Block", "defaultBlockState", block);
            Object item = call("world.level.block.Block", "asItem", block);
            String itemId = call("core.Registry", "getKey", items, item).toString().replace("minecraft:", "");
            out.append(first ? "" : ",\n").append('"').append(e.getKey()).append("\":{");
            first = false;
            out.append("\"item\":\"").append(itemId).append("\"");
            out.append(",\"full\":").append(call(BASE, "isCollisionShapeFullBlock", def, empty, zero));
            out.append(",\"sturdyTop\":").append(call(BASE, "isFaceSturdy", def, empty, zero, up));
            out.append(",\"light\":").append(call(BASE, "getLightEmission", def));
            out.append(",\"falls\":").append(falling.isInstance(block));
            out.append(",\"entity\":").append(call(BASE, "hasBlockEntity", def));
            out.append(",\"ticks\":").append(call(BASE, "isRandomlyTicking", def));
            out.append(",\"fluid\":").append(!(boolean) call("world.level.material.FluidState", "isEmpty", call(BASE, "getFluidState", def)));
            out.append(",\"floats\":").append(canSurvive(def, emptyWorld, zero));
            out.append(",\"onCobble\":").append(canSurvive(def, cobbleWorld, zero));
            out.append(",\"default\":\"").append(props(def)).append("\",\"states\":{");
            Object definition = call("world.level.block.Block", "getStateDefinition", block);
            boolean firstState = true;
            for (Object s : (Iterable<?>) call("world.level.block.state.StateDefinition", "getPossibleStates", definition)) {
                Object color = call(BASE, "getMapColor", s, empty, zero);
                out.append(firstState ? "" : ",").append('"').append(props(s)).append("\":").append(field("world.level.material.MapColor", "id", color));
                firstState = false;
            }
            out.append("}}");
        }
        out.append("\n}}\n");
        Files.write(Path.of(argv[0]), out.toString().getBytes(StandardCharsets.UTF_8));
        System.exit(0);
    }

    /** "Block{minecraft:oak_log}[axis=y]" -> "axis=y" */
    static String props(Object state) {
        String s = state.toString();
        int i = s.indexOf('[');
        return i < 0 ? "" : s.substring(i + 1, s.length() - 1);
    }
}
