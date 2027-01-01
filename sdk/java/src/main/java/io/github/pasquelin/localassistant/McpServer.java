package io.github.pasquelin.localassistant;

import java.util.List;
import java.util.Map;

/** An MCP server used by the assistant. */
public sealed interface McpServer {
    String name();

    /** A program that the assistant starts. */
    record Command(String name, String command, List<String> args, Map<String, String> env) implements McpServer {}

    /** A service on the network. */
    record Http(String name, String url, Map<String, String> headers) implements McpServer {}
}
