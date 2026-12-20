package tr.lavuk.auth;

import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

final class LavukAuthSecurityTest {
    @Test
    void attemptLimiterBlocksRepeatedAttemptsForTheSameKey() {
        AuthState.AttemptLimiter limiter = new AuthState.AttemptLimiter();
        for (int attempt = 0; attempt < 5; attempt++) {
            assertTrue(limiter.permit("account:player", 5, 300, 1000));
        }
        assertFalse(limiter.permit("account:player", 5, 300, 1000));
    }

    @Test
    void attemptLimiterSeparatesDifferentAccounts() {
        AuthState.AttemptLimiter limiter = new AuthState.AttemptLimiter();
        for (int attempt = 0; attempt < 5; attempt++) {
            assertTrue(limiter.permit("account:first", 5, 300, 1000));
        }
        assertTrue(limiter.permit("account:second", 5, 300, 1000));
    }

    @Test
    void challengesExpireAndCannotBeReplayed() {
        AuthState.ChallengeRegistry challenges = new AuthState.ChallengeRegistry();
        challenges.put("nonce-hash", new AuthState.Challenge("Player", "127.0.0.1", 50));
        assertFalse(challenges.consume("nonce-hash", "Player", "127.0.0.1", 50));

        challenges.put("nonce-hash", new AuthState.Challenge("Player", "127.0.0.1", 75));
        assertTrue(challenges.consume("nonce-hash", "player", "127.0.0.1", 50));
        assertFalse(challenges.consume("nonce-hash", "player", "127.0.0.1", 50));
    }

    @Test
    void expiredAndRevokedSessionsAreRejected() {
        AuthState.SessionRegistry sessions = new AuthState.SessionRegistry();
        sessions.put("token-hash", new AuthState.Session("Player", 100));
        assertTrue(sessions.get("token-hash", 99) != null);
        assertFalse(sessions.get("token-hash", 100) != null);

        sessions.put("token-hash", new AuthState.Session("Player", 200));
        sessions.revoke("token-hash");
        assertFalse(sessions.get("token-hash", 150) != null);
    }
}
