@testable import SheprdRemoteCore
@testable import SheprdTerminal
import Testing

struct TermEchoTests {
    let start = ContinuousClock.now

    func at(_ milliseconds: Int) -> TermEcho.Instant { start + .milliseconds(milliseconds) }

    @Test func keepsTheLineWhileTypingAndClearsAfterAPause() {
        var echo = TermEcho()
        echo.queue(.keys(["l", "s", "space", "minus", "l", "enter"]), at: at(0))
        #expect(echo.text == "ls -l⏎")
        echo.sending(6, at: at(0))
        echo.delivered(at: at(40))
        #expect(echo.allTaken)
        // Taken, but typing paused only just now: the line stays whole.
        echo.settle(at: at(1000))
        #expect(echo.text == "ls -l⏎")
        echo.settle(at: at(2000))
        #expect(echo.text.isEmpty)
    }

    @Test func typingAgainKeepsWhatWasTakenOnTheLine() {
        var echo = TermEcho()
        echo.queue(.keys(["a"]), at: at(0))
        echo.sending(1, at: at(0))
        echo.delivered(at: at(40))
        echo.queue(.keys(["b"]), at: at(1500))
        echo.settle(at: at(2040))
        #expect(echo.text == "ab")
    }

    @Test func aLineWithInputNotTakenYetNeverClears() {
        var echo = TermEcho()
        echo.queue(.keys(["a"]), at: at(0))
        echo.sending(1, at: at(0))
        #expect(!echo.allTaken)
        echo.settle(at: at(10_000))
        #expect(echo.text == "a")
        echo.delivered(at: at(10_040))
        echo.settle(at: at(10_040))
        #expect(echo.text.isEmpty)
    }

    @Test func backspaceTakesBackWhatItCanAndIgnoresTheRest() {
        var echo = TermEcho()
        echo.queue(.keys(["a", "b", "backspace"]), at: at(0))
        #expect(echo.text == "a")
        echo.queue(.keys(["backspace", "backspace", "ctrl+c", "up"]), at: at(10))
        #expect(echo.text.isEmpty)
    }

    @Test func typingAfterLeadingBackspacesShowsOnlyNewText() {
        var echo = TermEcho()
        echo.queue(.keys(Array(repeating: "backspace", count: 5)), at: at(0))
        #expect(echo.text.isEmpty)
        echo.queue(.keys(["e", "n", "space", "C", "L", "I"]), at: at(10))
        #expect(echo.text == "en CLI")
        echo.queue(.keys(["backspace"]), at: at(20))
        #expect(echo.text == "en CL")
    }

    @Test func aFailedRequestDropsEverything() {
        var echo = TermEcho()
        echo.queue(.keys(["a"]), at: at(0))
        echo.queue(.paste("long text"), at: at(0))
        echo.queue(.keys(["b"]), at: at(0))
        #expect(echo.text == "ab")
        echo.sending(1, at: at(0))
        echo.clear()
        #expect(echo.text.isEmpty)
    }

    @Test func backspaceCancelsUnsentCharsLocallyAndSendsBackspaceOnceSent() {
        var queue = TermSendQueue()
        queue.enqueue([.keys(["a"])], at: at(0))
        // "a" leaves in flight.
        let first = queue.popNext(at: at(0))
        #expect(first?.send == .keys(["a"]))
        // "b", "space", "c" wait in the queue while "a" is in flight.
        queue.enqueue([.keys(["b", "space", "c"])], at: at(10))
        #expect(queue.echo.text == "ab c")
        // Two backspaces cancel "c" and "space" locally without queueing backspace.
        queue.enqueue([.keys(["backspace"])], at: at(20))
        queue.enqueue([.keys(["backspace"])], at: at(30))
        #expect(queue.echo.text == "ab")
        #expect(queue.pending == [.init(send: .keys(["b"]))])
        // One more cancels "b", leaving nothing queued to send.
        queue.enqueue([.keys(["backspace"])], at: at(40))
        #expect(queue.echo.text == "a")
        #expect(queue.isEmpty)
        // Another backspace hits "a" which was already sent, so backspace IS sent.
        queue.enqueue([.keys(["backspace"])], at: at(50))
        #expect(queue.echo.text.isEmpty)
        #expect(queue.pending == [.init(send: .keys(["backspace"]))])
        // A second backspace for already-sent text does NOT cancel the first backspace.
        queue.enqueue([.keys(["backspace"])], at: at(60))
        #expect(queue.echo.text.isEmpty)
        #expect(queue.pending == [.init(send: .keys(["backspace", "backspace"]))])
    }

    @Test func backspaceDoesNotCancelNonPrintableKeysOrPastes() {
        var queue = TermSendQueue()
        queue.enqueue([.keys(["a", "enter"])], at: at(0))
        queue.enqueue([.keys(["backspace"])], at: at(10))
        #expect(queue.pending == [.init(send: .keys(["a", "enter", "backspace"]))])

        var withTab = TermSendQueue()
        withTab.enqueue([.keys(["a", "tab", "backspace"])], at: at(0))
        #expect(withTab.pending == [.init(send: .keys(["a", "tab", "backspace"]))])

        var withPaste = TermSendQueue()
        withPaste.enqueue([.keys(["a"]), .paste("hello")], at: at(0), tag: 1)
        withPaste.enqueue([.keys(["backspace"])], at: at(10))
        #expect(withPaste.pending == [
            .init(send: .keys(["a"])),
            .init(send: .paste("hello"), tag: 1),
            .init(send: .keys(["backspace"])),
        ])
    }

    @Test func backspaceCrossesMaxKeysBatchBoundary() {
        var queue = TermSendQueue()
        let full = Array(repeating: "a", count: TermInput.maxKeys)
        queue.enqueue([.keys(full)], at: at(0))
        queue.enqueue([.keys(["b"])], at: at(10))
        #expect(queue.pending.count == 2)
        // First backspace drops the second batch; second trims the first batch.
        queue.enqueue([.keys(["backspace", "backspace"])], at: at(20))
        #expect(queue.pending.count == 1)
        #expect(queue.pending[0].send == .keys(Array(repeating: "a", count: TermInput.maxKeys - 1)))
    }
}
