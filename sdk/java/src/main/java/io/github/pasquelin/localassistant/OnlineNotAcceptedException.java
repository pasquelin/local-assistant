package io.github.pasquelin.localassistant;

/** The person did not agree to use the online model: show them the text, then call {@code acceptOnline}. */
public final class OnlineNotAcceptedException extends AssistantException {
    private static final long serialVersionUID = 1;
    private final transient OnlineWarning warning;

    OnlineNotAcceptedException(OnlineWarning warning) {
        super("the online model is not accepted: " + warning.address());
        this.warning = warning;
    }

    public OnlineWarning warning() {
        return warning;
    }
}
