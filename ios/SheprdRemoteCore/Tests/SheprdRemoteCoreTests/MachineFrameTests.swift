import Foundation
import SheprdRemoteCore
import Testing

struct MachineFrameTests {
    @Test func pacerBacksOffWhenIdleAndResetsOnChange() {
        var pacer = MachineFramePacer()
        #expect(pacer.nextDelayMs() == MachineFramePacer.liveFastMs)

        let first = pacer.record(changed: false, rttMs: 90, expanded: false)
        #expect(first == MachineFramePacer.liveFastMs * 2)

        let second = pacer.record(changed: false, rttMs: 90, expanded: false)
        #expect(second == MachineFramePacer.liveFastMs * 4)

        let capped = pacer.record(changed: false, rttMs: 90, expanded: false)
        #expect(capped == MachineFramePacer.liveMaxIdleMs)

        let snapped = pacer.record(changed: true, rttMs: 90, expanded: false)
        #expect(snapped == MachineFramePacer.liveFastMs)
    }

    @Test func pacerAdaptsWidthAndSlowModeParams() {
        var pacer = MachineFramePacer(mode: .live, width: 640)
        _ = pacer.record(changed: true, rttMs: 900, expanded: false)
        #expect(pacer.requestParams(expanded: false).width < 640)

        pacer.setMode(.slow)
        let slow = pacer.requestParams(expanded: true)
        #expect(slow.width <= 480)
        #expect(slow.quality == 45)
        #expect(pacer.nextDelayMs() == MachineFramePacer.slowFastMs)

        pacer.toggleSpeed()
        #expect(pacer.mode == .onAction)
        #expect(!pacer.mode.pollsPeriodically)
        #expect(pacer.requestParams(expanded: false).quality == 65)
        pacer.toggleSpeed()
        #expect(pacer.mode == .live)
    }

    @Test func homeDecodesMachinesAndResolvesPaneBinding() throws {
        let json = """
        {
          "api": 1,
          "computer": "Studio",
          "fingerprint": "AA:BB",
          "connected": true,
          "waiting": 0,
          "workspaces": [],
          "machines": [
            {
              "name": "linux-dev",
              "os": "linux",
              "state": "running",
              "panes": ["w1:p2"],
              "workspaces": ["w1"],
              "action_seq": 5,
              "last_action": "Clicking (640, 400)"
            }
          ]
        }
        """
        let home = try JSONDecoder().decode(Home.self, from: Data(json.utf8))
        #expect(home.activeMachines.count == 1)
        let vm = home.machine(forPane: "w1:p2", workspace: nil)
        #expect(vm?.name == "linux-dev")
        #expect(vm?.actionSeq == 5)
        #expect(vm?.lastAction == "Clicking (640, 400)")
        #expect(home.machine(forPane: "other", workspace: "w1")?.name == "linux-dev")
        #expect(home.machine(forPane: "other", workspace: "w2") == nil)
    }

    @Test func liveTargetPrefersDirectPaneBindingsOverWorkspaceVM() {
        let vm = Home.Machine(
            name: "workspace-vm",
            os: "linux",
            state: "running",
            panes: ["w1:vm-pane"],
            workspaces: ["w1"]
        )
        let android = Home.Display(
            id: "dsp-pixel",
            target: "android:emulator-5554",
            kind: "android_device",
            label: "Pixel 9",
            state: "device",
            panes: ["w1:android-pane"]
        )
        let home = Home(
            api: 1,
            computer: "Studio",
            fingerprint: "AA:BB",
            connected: true,
            waiting: 0,
            workspaces: [],
            machines: [vm],
            displays: [android]
        )

        let boundDisplay = home.liveTarget(forPane: "w1:android-pane", workspace: "w1")
        #expect(boundDisplay?.displayId == "dsp-pixel")
        #expect(boundDisplay?.name == "Pixel 9")

        let boundVM = home.liveTarget(forPane: "w1:vm-pane", workspace: "w1")
        #expect(boundVM?.displayId == nil)
        #expect(boundVM?.name == "workspace-vm")

        let fallbackVM = home.liveTarget(forPane: "w1:other", workspace: "w1")
        #expect(fallbackVM?.displayId == nil)
        #expect(fallbackVM?.name == "workspace-vm")
    }
}
