import Testing
@testable import SheprdRemoteCore

@Suite struct OpenNearbyTests {
    private typealias Visits = NearbyVisits<String, String>

    @Test func savedValuesAreStable() {
        #expect(OpenNearby(rawValue: "off") == .off)
        #expect(OpenNearby(rawValue: "offer") == .offer)
        #expect(OpenNearby(rawValue: "automatic") == .automatic)
        #expect(OpenNearby.fallback == .offer)
    }

    @Test func nothingIsOfferedAwayFromTheComputer() {
        let visits = Visits()
        #expect(!visits.showsButton(visit: nil, setting: .offer))
        #expect(!visits.showsCapsule("c1", on: "studio", visit: nil, setting: .offer))
        #expect(!visits.opensOnItsOwn("c1", on: "studio", visit: nil, setting: .automatic))
    }

    @Test func offeringShowsTheCapsuleUntilUsedOrClosed() {
        var visits = Visits()
        #expect(visits.showsCapsule("c1", on: "studio", visit: 1, setting: .offer))
        #expect(!visits.opensOnItsOwn("c1", on: "studio", visit: 1, setting: .offer), "an offer waits for a tap")
        visits.didShow("c1", on: "studio", visit: 1)
        #expect(!visits.showsCapsule("c1", on: "studio", visit: 1, setting: .offer))
        #expect(visits.showsButton(visit: 1, setting: .offer), "the button stays to show it again")
        visits.dismiss("c2", on: "studio", visit: 1)
        #expect(!visits.showsCapsule("c2", on: "studio", visit: 1, setting: .offer))
        #expect(visits.showsCapsule("c3", on: "studio", visit: 1, setting: .offer))
    }

    @Test func automaticOpensOncePerChatPerStayWhateverTheScreen() {
        var visits = Visits()
        #expect(visits.opensOnItsOwn("c1", on: "studio", visit: 1, setting: .automatic))
        #expect(!visits.showsCapsule("c1", on: "studio", visit: 1, setting: .automatic), "nothing to offer: it opens")
        visits.didShow("c1", on: "studio", visit: 1)
        // Back on the chat in the same stay, as an iPad's detail rebuilds it.
        #expect(!visits.opensOnItsOwn("c1", on: "studio", visit: 1, setting: .automatic))
        #expect(visits.opensOnItsOwn("c2", on: "studio", visit: 1, setting: .automatic))
    }

    @Test func aNewStayRearmsAndComputersAreApart() {
        var visits = Visits()
        visits.didShow("c1", on: "studio", visit: 1)
        visits.dismiss("c2", on: "studio", visit: 1)
        #expect(visits.opensOnItsOwn("c1", on: "studio", visit: 2, setting: .automatic))
        #expect(visits.showsCapsule("c2", on: "studio", visit: 2, setting: .offer))
        #expect(visits.opensOnItsOwn("c1", on: "laptop", visit: 1, setting: .automatic))
    }

    @Test func offShowsNothing() {
        let visits = Visits()
        #expect(!visits.showsButton(visit: 1, setting: .off))
        #expect(!visits.showsCapsule("c1", on: "studio", visit: 1, setting: .off))
        #expect(!visits.opensOnItsOwn("c1", on: "studio", visit: 1, setting: .off))
    }
}
