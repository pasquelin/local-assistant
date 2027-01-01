package io.github.pasquelin.localassistant;

import java.util.List;

/** Without choices, the person writes. With {@code isMultiple}, they can take several choices. */
public record Question(String question, List<String> choices, boolean isMultiple) {}
