import Testing
@testable import SheprdRemoteCore

@Suite("AppFont & AppTextSize")
struct AppFontTests {
    @Test("Bundled geek fonts provide regular and bold PostScript names")
    func bundledGeekFontsHavePostScriptNames() {
        let bundled: [AppFont] = [.firaCode, .monaspaceNeon, .monaspaceKrypton, .victorMono, .fantasque]
        for font in bundled {
            #expect(font.isMonospace)
            #expect(font.regularPostScriptName != nil)
            #expect(font.boldPostScriptName != nil)
        }
    }

    @Test("System font designs use nil PostScript names")
    func systemFontsUseBuiltInDesigns() {
        let builtIn: [AppFont] = [.system, .rounded, .serif, .mono]
        for font in builtIn {
            #expect(font.regularPostScriptName == nil)
            #expect(font.boldPostScriptName == nil)
        }
        #expect(AppFont.mono.isMonospace)
        #expect(!AppFont.system.isMonospace)
    }

    @Test("Text size scales increase monotonically")
    func textSizeScalesIncrease() {
        let scales = AppTextSize.allCases.map(\.scale)
        #expect(scales == scales.sorted())
        #expect(AppTextSize.standard.scale == 1.0)
    }
}
