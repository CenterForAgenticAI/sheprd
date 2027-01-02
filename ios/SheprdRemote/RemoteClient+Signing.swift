import SheprdRemoteCore

/// Signing agents' commits: the key all computers share, and commits waiting
/// for the key this device made before that.
extension RemoteClient {
    /// The commits waiting there for this phone's signature. A computer too
    /// old to ask for one answers 404.
    func signingRequests(bearer: String) async throws -> SigningRequests {
        try await send("GET", "/api/v2/signing/requests", bearer: bearer)
    }

    func decideSigning(_ id: String, _ decision: SigningDecision, bearer: String) async throws -> SigningDecided.Outcome {
        let answer: SigningDecided = try await send("POST", "/api/v2/signing/requests/\(id)", body: decision, bearer: bearer)
        return answer.outcome
    }

    func enrollSigningKey(_ key: String, bearer: String) async throws {
        let _: SigningEnrolled = try await send("PUT", "/api/v2/signing/key", body: SigningEnrollment(key: key), bearer: bearer)
    }

    func forgetSigningKey(bearer: String) async throws {
        let _: SigningEnrolled = try await send("DELETE", "/api/v2/signing/key", bearer: bearer)
    }

    /// The key every computer signs with, as this one has it. One too old to
    /// share a key with phones answers 404.
    func sharedSigning(bearer: String) async throws -> SharedSigning {
        try await send("GET", "/api/v2/signing/shared", bearer: bearer)
    }

    func setSigningMode(_ mode: SigningMode, bearer: String) async throws -> SharedSigning {
        try await send("PUT", "/api/v2/signing/shared", body: mode, bearer: bearer)
    }

    func makeSharedSigningKey(bearer: String) async throws -> SharedSigning {
        // Its app may take a while to make one and copy it there.
        try await send("POST", "/api/v2/signing/shared", bearer: bearer, timeout: 30)
    }

    /// Names the key, as this may be sent long after the person asked.
    func removeSharedSigningKey(_ key: String, bearer: String) async throws -> SharedSigning {
        try await send("DELETE", "/api/v2/signing/shared", body: SharedSigningRemoval(key: key), bearer: bearer)
    }
}
