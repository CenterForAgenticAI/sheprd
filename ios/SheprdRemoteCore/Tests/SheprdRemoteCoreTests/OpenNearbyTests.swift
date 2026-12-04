import Testing
@testable import SheprdRemoteCore

@Suite struct OpenNearbyTests {
    @Test func savedValuesAreStable() {
        #expect(OpenNearby(rawValue: "off") == .off)
        #expect(OpenNearby(rawValue: "offer") == .offer)
        #expect(OpenNearby(rawValue: "automatic") == .automatic)
        #expect(OpenNearby.fallback == .offer)
    }

    @Test func nothingIsOfferedAwayFromTheComputer() {
        var chat = NearbyChat()
        let opens = chat.update(near: false, setting: .automatic)
        #expect(!opens)
        #expect(!chat.showsButton(.offer))
        #expect(!chat.showsCapsule(.offer))
    }

    @Test func offeringShowsTheCapsuleUntilUsedOrClosed() {
        var chat = NearbyChat()
        let opens = chat.update(near: true, setting: .offer)
        #expect(!opens, "an offer waits for a tap")
        #expect(chat.showsCapsule(.offer))
        #expect(chat.showsButton(.offer))
        chat.didShow()
        #expect(!chat.showsCapsule(.offer))
        #expect(chat.showsButton(.offer), "the button stays to show it again")
        var closed = NearbyChat()
        _ = closed.update(near: true, setting: .offer)
        closed.dismiss()
        #expect(!closed.showsCapsule(.offer))
    }

    @Test func automaticOpensOncePerChatWhileNear() {
        var chat = NearbyChat()
        let opens = chat.update(near: true, setting: .automatic)
        #expect(opens)
        #expect(!chat.showsCapsule(.automatic), "nothing to offer: it opens")
        chat.didShow()
        // Signal readings come again while near; it opened already.
        let opensAgain = chat.update(near: true, setting: .automatic)
        #expect(!opensAgain)
    }

    @Test func walkingAwayRearmsTheNextArrival() {
        var chat = NearbyChat()
        _ = chat.update(near: true, setting: .offer)
        chat.dismiss()
        _ = chat.update(near: false, setting: .offer)
        _ = chat.update(near: true, setting: .offer)
        #expect(chat.showsCapsule(.offer))
        var automatic = NearbyChat()
        _ = automatic.update(near: true, setting: .automatic)
        automatic.didShow()
        _ = automatic.update(near: false, setting: .automatic)
        let opens = automatic.update(near: true, setting: .automatic)
        #expect(opens)
    }

    @Test func offShowsNothing() {
        var chat = NearbyChat()
        let opens = chat.update(near: true, setting: .off)
        #expect(!opens)
        #expect(!chat.showsButton(.off))
        #expect(!chat.showsCapsule(.off))
    }
}
