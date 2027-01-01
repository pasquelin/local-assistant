package io.github.pasquelin.localassistant;

import com.google.gson.JsonObject;
import java.nio.file.Path;
import java.util.List;
import java.util.Objects;

/**
 * @param program path of the {@code local-assistant} program
 * @param application what the assistant can do, as JSON: a field with a wrong name is refused
 * @param settings settings of the application, or null. {@code locked} prevents the person from changing some
 * @param mcpServers servers that the assistant uses
 */
public record Options(Path program, JsonObject application, JsonObject settings, List<McpServer> mcpServers) {
    public Options {
        Objects.requireNonNull(program);
        Objects.requireNonNull(application);
        mcpServers = List.copyOf(mcpServers);
    }

    public Options(Path program, JsonObject application) {
        this(program, application, null, List.of());
    }
}
