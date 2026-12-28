import Foundation
import Testing
@testable import SheprdRemoteCore

/// Leaving Wi-Fi with a chat open: the socket to the computer's local
/// address looks open, and what the person sends goes nowhere.
struct NetworkMoveTests {
    @Test func onlyAnotherNetworkOrOneThatCameBackIsAMove() {
        var network = NetworkMove()
        #expect(!network.moved(to: "en0"))
        #expect(!network.moved(to: "en0"))
        #expect(network.moved(to: "pdp_ip0"))
        #expect(!network.moved(to: "pdp_ip0"))
        #expect(!network.moved(to: nil))
        #expect(!network.moved(to: nil))
        #expect(network.moved(to: "pdp_ip0"))
        #expect(network.moved(to: "en0"))
    }

    @Test func aLaunchWithoutANetworkMovesOnceThereIsOne() {
        var network = NetworkMove()
        #expect(!network.moved(to: nil))
        #expect(network.moved(to: "en0"))
    }

    @Test func aRestartAfterLeavingWiFiGoesFromTheLocalAddressToTheRelay() async {
        let (lan, relay) = ("https://192.168.1.5:7443", "https://127.0.0.1:50000")
        let computer = FakeComputer()
        await computer.setPing(lan, mac)
        let link = ComputerLink(fingerprint: mac, origins: [lan, relay], io: await computer.io())
        await link.start()
        await until { await computer.connects == [lan] }
        // The local address stops answering, but its socket never says so.
        await computer.stopAnswering(lan)
        await computer.setPing(relay, mac)
        await link.restart()
        await until { await computer.connects.count == 2 }
        #expect(await computer.connects == [lan, relay])
        await link.stop()
    }
}
