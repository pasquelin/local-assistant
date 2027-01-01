package io.github.pasquelin.localassistant;

/**
 * What the person must know before they agree to use an online model.
 *
 * @param hasKey a key is already in the protected storage of the system
 */
public record OnlineWarning(String address, String model, String text, boolean hasKey) {}
