import java.io.BufferedReader;
import java.io.ByteArrayInputStream;
import java.io.InputStreamReader;
import java.util.HexFormat;
import java.util.Properties;
import java.util.TreeSet;

/** Optional differential oracle; each stdin line is one hex-encoded source. */
public final class PropertiesOracle {
    private static final class ScalarRefusal extends RuntimeException {}

    private static boolean unpaired(String value) {
        for (int i = 0; i < value.length(); i++) {
            char unit = value.charAt(i);
            if (Character.isHighSurrogate(unit)) {
                if (i + 1 == value.length() || !Character.isLowSurrogate(value.charAt(i + 1))) return true;
                i++;
            } else if (Character.isLowSurrogate(unit)) {
                return true;
            }
        }
        return false;
    }

    private static final class ScalarProperties extends Properties {
        @Override
        public synchronized Object put(Object key, Object value) {
            // load calls put for every successfully decoded occurrence. Stop
            // here so an overwritten unpaired occurrence cannot disappear.
            if (unpaired((String) key) || unpaired((String) value)) throw new ScalarRefusal();
            return super.put(key, value);
        }
    }

    private static String units(String value) {
        var out = new StringBuilder();
        for (int i = 0; i < value.length(); i++) out.append(String.format("%04x", (int) value.charAt(i)));
        return out.toString();
    }

    public static void main(String[] args) throws Exception {
        var input = new BufferedReader(new InputStreamReader(System.in));
        String line;
        while ((line = input.readLine()) != null) {
            try {
                var properties = new ScalarProperties();
                properties.load(new ByteArrayInputStream(HexFormat.of().parseHex(line)));
                var rows = new TreeSet<String>();
                for (String key : properties.stringPropertyNames()) {
                    rows.add(units(key) + ":" + units(properties.getProperty(key)));
                }
                System.out.println(String.join(";", rows));
            } catch (ScalarRefusal error) {
                System.out.println("SURROGATE");
            } catch (IllegalArgumentException error) {
                System.out.println("ERR");
            }
        }
    }
}
