package io.github.pasquelin.localassistant;

import java.util.concurrent.CompletableFuture;
import java.util.function.Consumer;

/** Tells that the person stopped the request: the card must close. */
public final class StopSignal {
    private final CompletableFuture<Void> refused = new CompletableFuture<>();
    private final CompletableFuture<Void> stopped = new CompletableFuture<>();
    private final Consumer<Runnable> guard;

    /** @param guard runs a function of the application, and reports its error */
    StopSignal(Consumer<Runnable> guard) {
        this.guard = guard;
    }

    public boolean isStopped() {
        return refused.isDone();
    }

    /** Runs {@code close} when the request stops, or now if it already stopped. */
    public void onStop(Runnable close) {
        stopped.thenRun(() -> guard.accept(close));
    }

    /** Runs before the functions of the application: one of them can block. */
    void first(Runnable refuse) {
        refused.thenRun(refuse);
    }

    void stop() {
        refused.complete(null);
        stopped.complete(null);
    }
}
