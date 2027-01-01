package io.github.pasquelin.localassistant;

/** The reason given by the program, or the link that is closed. */
public class AssistantException extends RuntimeException {
    private static final long serialVersionUID = 1;

    public AssistantException(String message) {
        super(message);
    }

    public AssistantException(String message, Throwable cause) {
        super(message, cause);
    }

    static AssistantException closed() {
        return new AssistantException("the assistant is closed, or its program stopped");
    }
}
