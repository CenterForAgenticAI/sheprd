import Foundation

/// Constants shared across multi-provider full Sheprd server + relay deploys.
public enum DigitalOceanConstants {
    public static let apiBase = "https://api.digitalocean.com/v2"
    public static let tokensURL = URL(string: "https://cloud.digitalocean.com/account/api/tokens")!
    public static let serverTag = "sheprd-server"
    public static let relayTag = "sheprd-relay"
    public static let dropletImage = "ubuntu-24-04-x64"
}

/// Supported cloud VPS providers for one-click full Sheprd server deploys.
public enum ServerProvider: String, CaseIterable, Identifiable, Codable, Sendable {
    case digitalOcean = "digitalocean"
    case hetzner = "hetzner"
    case linode = "linode"
    case vultr = "vultr"

    public var id: String { rawValue }

    public var displayName: String {
        switch self {
        case .digitalOcean: "DigitalOcean"
        case .hetzner: "Hetzner"
        case .linode: "Linode"
        case .vultr: "Vultr"
        }
    }

    public var instanceNoun: String {
        switch self {
        case .digitalOcean: "droplet"
        case .hetzner: "server"
        case .linode: "Linode"
        case .vultr: "instance"
        }
    }

    public var defaultRegion: String {
        switch self {
        case .digitalOcean: "nyc3"
        case .hetzner: "nbg1"
        case .linode: "us-east"
        case .vultr: "ewr"
        }
    }

    public var keychainAccount: String {
        "\(rawValue).api.token"
    }

    public var tokensURL: URL {
        switch self {
        case .digitalOcean: URL(string: "https://cloud.digitalocean.com/account/api/tokens")!
        case .hetzner: URL(string: "https://console.hetzner.cloud")!
        case .linode: URL(string: "https://cloud.linode.com/profile/tokens")!
        case .vultr: URL(string: "https://my.vultr.com/settings/#settingsapi")!
        }
    }

    public var oauthAppsURL: URL? {
        switch self {
        case .digitalOcean, .hetzner: nil
        case .linode: URL(string: "https://cloud.linode.com/profile/clients")
        case .vultr: URL(string: "https://my.vultr.com/settings/#settingsapi")
        }
    }

    public var tokenPlaceholder: String {
        switch self {
        case .digitalOcean: "dop_v1_…"
        case .hetzner: "Hetzner project API token…"
        case .linode: "Linode personal access token…"
        case .vultr: "Vultr API key…"
        }
    }

    public var tokenHint: String {
        switch self {
        case .digitalOcean:
            "Paste a DigitalOcean Personal Access Token with Read & Write scopes."
        case .hetzner:
            "Hetzner Cloud has no OAuth API. Create a Read & Write token in Hetzner Console (Project → Security → API Tokens)."
        case .linode:
            "Paste a Linode Personal Access Token with Linodes (Read/Write) and Account (Read Only) scopes."
        case .vultr:
            "Paste a Vultr API key. Enable Allow All IPv4/IPv6 in Vultr API Access Control for mobile use."
        }
    }

    public var supportsArchChoice: Bool { self == .hetzner }
    public var supportsOAuth: Bool { self != .hetzner }
    public var currency: ServerCurrency { self == .hetzner ? .eur : .usd }
}

public enum ServerCurrency: String, Codable, Equatable, Sendable {
    case usd
    case eur

    public var symbol: String {
        switch self {
        case .usd: "$"
        case .eur: "€"
        }
    }
}

public enum CpuArch: String, Codable, Equatable, Sendable {
    case x86_64
    case arm64

    public var label: String {
        switch self {
        case .x86_64: "x86"
        case .arm64: "ARM64"
        }
    }
}

public enum ArchFilter: String, CaseIterable, Identifiable, Codable, Sendable {
    case all
    case arm64
    case x86_64

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .all: "All"
        case .arm64: "ARM64 (Ampere)"
        case .x86_64: "x86 (Dedicated)"
        }
    }

    public func matches(_ arch: CpuArch) -> Bool {
        switch self {
        case .all: true
        case .arm64: arch == .arm64
        case .x86_64: arch == .x86_64
        }
    }
}

/// Instant 1-tap beefy presets (4 vCPU up to 64 vCPU), mapped per provider and
/// architecture preference.
public enum ServerPreset: String, CaseIterable, Identifiable, Codable, Sendable {
    case standard
    case fast
    case heavy
    case monster
    case ultra
    case max

    public var id: String { rawValue }

    public var slug: String { slug(for: .digitalOcean, arch: .all) }

    public func slug(for provider: ServerProvider, arch: ArchFilter = .all) -> String {
        switch provider {
        case .digitalOcean:
            switch self {
            case .standard: "s-4vcpu-8gb"
            case .fast: "c-8"
            case .heavy: "c-16"
            case .monster: "c-32"
            case .ultra: "c-48"
            case .max: "c-60"
            }
        case .hetzner:
            switch arch {
            case .arm64:
                switch self {
                case .standard: "cax21"
                case .fast: "cax31"
                case .heavy, .monster, .ultra, .max: "cax41"
                }
            case .x86_64:
                switch self {
                case .standard: "cpx31"
                case .fast: "ccx23"
                case .heavy: "ccx33"
                case .monster: "ccx43"
                case .ultra: "ccx53"
                case .max: "ccx63"
                }
            case .all:
                switch self {
                case .standard: "cax21"
                case .fast: "cax31"
                case .heavy: "cax41"
                case .monster: "ccx43"
                case .ultra: "ccx53"
                case .max: "ccx63"
                }
            }
        case .linode:
            switch self {
            case .standard: "g6-standard-4"
            case .fast: "g6-dedicated-8"
            case .heavy: "g6-dedicated-16"
            case .monster: "g6-dedicated-32"
            case .ultra: "g6-dedicated-48"
            case .max: "g6-dedicated-64"
            }
        case .vultr:
            switch self {
            case .standard: "vc2-4c-8gb"
            case .fast: "voc-c-8c-16gb-150s-amd"
            case .heavy: "voc-c-16c-32gb-300s-amd"
            case .monster: "voc-c-32c-64gb-600s-amd"
            case .ultra: "voc-c-48c-96gb-900s-amd"
            case .max: "voc-c-64c-128gb-1200s-amd"
            }
        }
    }

    public var title: String {
        switch self {
        case .standard: "Standard"
        case .fast: "Fast"
        case .heavy: "Heavy"
        case .monster: "Monster"
        case .ultra: "Ultra"
        case .max: "Max"
        }
    }

    public var vcpus: Int {
        switch self {
        case .standard: 4
        case .fast: 8
        case .heavy: 16
        case .monster: 32
        case .ultra: 48
        case .max: 60
        }
    }

    public var memoryGB: Int {
        switch self {
        case .standard: 8
        case .fast: 16
        case .heavy: 32
        case .monster: 64
        case .ultra: 96
        case .max: 120
        }
    }

    public var diskGB: Int {
        switch self {
        case .standard: 160
        case .fast: 100
        case .heavy: 200
        case .monster: 400
        case .ultra: 600
        case .max: 750
        }
    }

    public var estMonthlyUSD: Int {
        switch self {
        case .standard: 48
        case .fast: 168
        case .heavy: 336
        case .monster: 672
        case .ultra: 1008
        case .max: 1260
        }
    }

    public var fallbackSize: ServerSize { fallbackSize(for: .digitalOcean, arch: .all) }

    public func fallbackSize(for provider: ServerProvider, arch: ArchFilter = .all) -> ServerSize {
        let s = slug(for: provider, arch: arch)
        switch provider {
        case .digitalOcean:
            return ServerSize(
                slug: s,
                memoryMB: memoryGB * 1024,
                vcpus: vcpus,
                diskGB: diskGB,
                priceMonthly: Double(estMonthlyUSD),
                priceHourly: Double(estMonthlyUSD) / 672.0,
                regions: [],
                available: true,
                description: self == .standard ? "Basic" : "CPU-Optimized",
                currency: .usd,
                architecture: .x86_64
            )
        case .hetzner:
            let spec: (Int, Int, Int, Double, String) = switch s {
            case "cax21": (4, 8, 80, 6.49, "Ampere ARM64")
            case "cax31": (8, 16, 160, 12.49, "Ampere ARM64")
            case "cax41": (16, 32, 320, 24.49, "Ampere ARM64")
            case "cpx31": (4, 8, 160, 13.49, "Shared x86")
            case "ccx23": (4, 16, 160, 24.49, "Dedicated x86")
            case "ccx33": (8, 32, 240, 48.49, "Dedicated x86")
            case "ccx43": (16, 64, 360, 96.49, "Dedicated x86")
            case "ccx53": (32, 128, 600, 192.49, "Dedicated x86")
            default: (48, 192, 960, 288.49, "Dedicated x86")
            }
            return ServerSize(
                slug: s,
                memoryMB: spec.1 * 1024,
                vcpus: spec.0,
                diskGB: spec.2,
                priceMonthly: spec.3,
                priceHourly: spec.3 / 672.0,
                regions: [],
                available: true,
                description: spec.4,
                currency: .eur,
                architecture: s.hasPrefix("cax") ? .arm64 : .x86_64
            )
        case .linode:
            let spec: (Int, Int, Int, Double, String) = switch self {
            case .standard: (4, 8, 160, 48, "Shared CPU")
            case .fast: (8, 16, 320, 144, "Dedicated CPU")
            case .heavy: (16, 32, 640, 288, "Dedicated CPU")
            case .monster: (32, 64, 1280, 576, "Dedicated CPU")
            case .ultra: (48, 96, 1920, 864, "Dedicated CPU")
            case .max: (64, 128, 2500, 1152, "Dedicated CPU")
            }
            return ServerSize(
                slug: s,
                memoryMB: spec.1 * 1024,
                vcpus: spec.0,
                diskGB: spec.2,
                priceMonthly: spec.3,
                priceHourly: spec.3 / 730.0,
                regions: [],
                available: true,
                description: spec.4,
                currency: .usd,
                architecture: .x86_64
            )
        case .vultr:
            let spec: (Int, Int, Int, Double, String) = switch self {
            case .standard: (4, 8, 160, 48, "Regular Cloud")
            case .fast: (8, 16, 150, 160, "CPU Optimized")
            case .heavy: (16, 32, 300, 320, "CPU Optimized")
            case .monster: (32, 64, 600, 640, "CPU Optimized")
            case .ultra: (48, 96, 900, 960, "CPU Optimized")
            case .max: (64, 128, 1200, 1280, "CPU Optimized")
            }
            return ServerSize(
                slug: s,
                memoryMB: spec.1 * 1024,
                vcpus: spec.0,
                diskGB: spec.2,
                priceMonthly: spec.3,
                priceHourly: spec.3 / 672.0,
                regions: [],
                available: true,
                description: spec.4,
                currency: .usd,
                architecture: .x86_64
            )
        }
    }
}

/// Normalized cloud server size across all 4 providers.
public struct ServerSize: Codable, Equatable, Identifiable, Sendable {
    public static let minMemoryMB = 2048

    public let slug: String
    public let memoryMB: Int
    public let vcpus: Int
    public let diskGB: Int
    public let priceMonthly: Double
    public let priceHourly: Double
    public let regions: [String]
    public let available: Bool
    public let description: String
    public let currency: ServerCurrency
    public let architecture: CpuArch

    public var id: String { slug }
    public var memoryGB: Int { (memoryMB + 512) / 1024 }

    enum CodingKeys: String, CodingKey {
        case slug, vcpus, regions, available, description, currency, architecture
        case memoryMB = "memory"
        case diskGB = "disk"
        case priceMonthly = "price_monthly"
        case priceHourly = "price_hourly"
    }

    public init(
        slug: String,
        memoryMB: Int,
        vcpus: Int,
        diskGB: Int,
        priceMonthly: Double,
        priceHourly: Double,
        regions: [String],
        available: Bool,
        description: String,
        currency: ServerCurrency = .usd,
        architecture: CpuArch = .x86_64
    ) {
        self.slug = slug
        self.memoryMB = memoryMB
        self.vcpus = vcpus
        self.diskGB = diskGB
        self.priceMonthly = priceMonthly
        self.priceHourly = priceHourly
        self.regions = regions
        self.available = available
        self.description = description
        self.currency = currency
        self.architecture = architecture
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        slug = try c.decode(String.self, forKey: .slug)
        memoryMB = try c.decode(Int.self, forKey: .memoryMB)
        vcpus = try c.decode(Int.self, forKey: .vcpus)
        diskGB = try c.decode(Int.self, forKey: .diskGB)
        priceMonthly = try c.decode(Double.self, forKey: .priceMonthly)
        priceHourly = try c.decode(Double.self, forKey: .priceHourly)
        regions = try c.decodeIfPresent([String].self, forKey: .regions) ?? []
        available = try c.decodeIfPresent(Bool.self, forKey: .available) ?? true
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        currency = try c.decodeIfPresent(ServerCurrency.self, forKey: .currency) ?? .usd
        architecture = try c.decodeIfPresent(CpuArch.self, forKey: .architecture) ?? .x86_64
    }

    public func available(in region: String) -> Bool {
        available && (regions.isEmpty || regions.contains(region))
    }

    public var tier: String {
        if !description.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return description }
        if slug.hasPrefix("c-") || slug.hasPrefix("c2-") { return "CPU-Optimized" }
        if slug.hasPrefix("g-") || slug.hasPrefix("gd-") { return "General Purpose" }
        if slug.hasPrefix("m-") || slug.hasPrefix("m3-") || slug.hasPrefix("m6-") { return "Memory-Optimized" }
        if slug.hasPrefix("so-") || slug.hasPrefix("so1_5-") { return "Storage-Optimized" }
        if slug.hasPrefix("gpu-") { return "GPU" }
        return "Basic"
    }

    public var displayLabel: String {
        let sym = currency.symbol
        let arch = architecture == .arm64 ? " · ARM64" : ""
        let hourly = String(format: "%@%.2f/hr", sym, priceHourly)
        let monthly = String(format: "%@%.0f/mo", sym, priceMonthly)
        return "\(vcpus) vCPU · \(memoryGB) GB · \(diskGB) GB NVMe\(arch) (\(hourly) · \(monthly))"
    }
}

public typealias DropletSize = ServerSize

/// Filters and sorts available sizes in `region` (and optional `arch`).
public enum DropletSizing {
    public static func sizes(
        in region: String,
        from live: [ServerSize],
        arch: ArchFilter = .all
    ) -> [ServerSize] {
        live.filter {
            $0.memoryMB >= ServerSize.minMemoryMB && $0.available(in: region) && arch.matches($0.architecture)
        }
        .sorted { a, b in
            if a.vcpus != b.vcpus { return a.vcpus < b.vcpus }
            if a.memoryMB != b.memoryMB { return a.memoryMB < b.memoryMB }
            if a.priceMonthly != b.priceMonthly { return a.priceMonthly < b.priceMonthly }
            return a.slug < b.slug
        }
    }

    public static func resolve(
        desiredSlug: String,
        in region: String,
        from live: [ServerSize],
        provider: ServerProvider = .digitalOcean,
        arch: ArchFilter = .all
    ) -> String? {
        if live.isEmpty { return desiredSlug }
        var available = sizes(in: region, from: live, arch: arch)
        if available.isEmpty && arch != .all {
            available = sizes(in: region, from: live, arch: .all)
        }
        guard !available.isEmpty else { return nil }
        if available.contains(where: { $0.slug == desiredSlug }) {
            return desiredSlug
        }
        let target: (Int, Int)
        if let exact = live.first(where: { $0.slug == desiredSlug }) {
            target = (exact.vcpus, exact.memoryMB)
        } else if let preset = ServerPreset.allCases.first(where: {
            $0.slug(for: provider, arch: arch) == desiredSlug || $0.slug(for: provider, arch: .all) == desiredSlug
        }) {
            let fb = preset.fallbackSize(for: provider, arch: arch)
            target = (fb.vcpus, fb.memoryMB)
        } else {
            target = (8, 16 * 1024)
        }
        return available.min { a, b in
            let scoreA = abs(a.vcpus - target.0) * 4 + abs(a.memoryMB - target.1) / 1024
            let scoreB = abs(b.vcpus - target.0) * 4 + abs(b.memoryMB - target.1) / 1024
            if scoreA != scoreB { return scoreA < scoreB }
            return a.priceMonthly < b.priceMonthly
        }?.slug
    }
}

/// One cloud datacenter region.
public struct ServerRegion: Codable, Equatable, Identifiable, Sendable {
    public let slug: String
    public let name: String
    public let available: Bool

    public var id: String { slug }

    public init(slug: String, name: String, available: Bool = true) {
        self.slug = slug
        self.name = name
        self.available = available
    }

    public static let defaults: [ServerRegion] = defaults(for: .digitalOcean)

    public static func defaults(for provider: ServerProvider) -> [ServerRegion] {
        switch provider {
        case .digitalOcean:
            [
                .init(slug: "nyc3", name: "New York 3"),
                .init(slug: "sfo3", name: "San Francisco 3"),
                .init(slug: "nyc1", name: "New York 1"),
                .init(slug: "atl1", name: "Atlanta 1"),
                .init(slug: "tor1", name: "Toronto 1"),
                .init(slug: "lon1", name: "London 1"),
                .init(slug: "ams3", name: "Amsterdam 3"),
                .init(slug: "fra1", name: "Frankfurt 1"),
                .init(slug: "sgp1", name: "Singapore 1"),
                .init(slug: "blr1", name: "Bangalore 1"),
                .init(slug: "syd1", name: "Sydney 1"),
            ]
        case .hetzner:
            [
                .init(slug: "nbg1", name: "Nuremberg (EU)"),
                .init(slug: "fsn1", name: "Falkenstein (EU)"),
                .init(slug: "hel1", name: "Helsinki (EU)"),
                .init(slug: "ash", name: "Ashburn (US East)"),
                .init(slug: "hil", name: "Hillsboro (US West)"),
                .init(slug: "sin", name: "Singapore (APAC)"),
            ]
        case .linode:
            [
                .init(slug: "us-east", name: "Newark, NJ"),
                .init(slug: "us-ord", name: "Chicago, IL"),
                .init(slug: "us-sea", name: "Seattle, WA"),
                .init(slug: "us-lax", name: "Los Angeles, CA"),
                .init(slug: "eu-central", name: "Frankfurt, DE"),
                .init(slug: "eu-west", name: "London, UK"),
                .init(slug: "ap-south", name: "Singapore, SG"),
                .init(slug: "ap-northeast", name: "Tokyo, JP"),
                .init(slug: "ap-southeast", name: "Sydney, AU"),
            ]
        case .vultr:
            [
                .init(slug: "ewr", name: "New Jersey (US East)"),
                .init(slug: "ord", name: "Chicago (US Central)"),
                .init(slug: "sjc", name: "Silicon Valley (US West)"),
                .init(slug: "sea", name: "Seattle (US West)"),
                .init(slug: "lhr", name: "London (UK)"),
                .init(slug: "ams", name: "Amsterdam (NL)"),
                .init(slug: "fra", name: "Frankfurt (DE)"),
                .init(slug: "sgp", name: "Singapore (SG)"),
                .init(slug: "nrt", name: "Tokyo (JP)"),
                .init(slug: "syd", name: "Sydney (AU)"),
            ]
        }
    }
}

public typealias DropletRegion = ServerRegion

/// SSH key on the user's cloud account (String id supports both numeric & UUID).
public struct ServerSSHKey: Codable, Equatable, Identifiable, Sendable {
    public let id: String
    public let name: String
    public let fingerprint: String
    public let publicKey: String?

    public init(id: String, name: String, fingerprint: String = "", publicKey: String? = nil) {
        self.id = id
        self.name = name
        self.fingerprint = fingerprint
        self.publicKey = publicKey
    }
}

public typealias DigitalOceanSSHKey = ServerSSHKey

/// Existing `sheprd-server` VM on the user's cloud account.
public struct ServerSummary: Equatable, Identifiable, Sendable {
    public let provider: ServerProvider
    public let id: String
    public let name: String
    public let status: String
    public let region: String
    public let sizeSlug: String
    public let vcpus: Int
    public let memoryMB: Int
    public let ipv4: String?
    public let createdAt: String

    public var memoryGB: Int { (memoryMB + 512) / 1024 }

    public var relayURL: String? {
        guard let ipv4 else { return nil }
        return "https://\(ipv4.replacingOccurrences(of: ".", with: "-")).sslip.io"
    }

    public var isReady: Bool {
        let s = status.lowercased()
        let ok = s == "active" || s == "running"
        guard let ip = ipv4, !ip.isEmpty, ip != "0.0.0.0" else { return false }
        return ok
    }

    public init(
        provider: ServerProvider = .digitalOcean,
        id: String,
        name: String,
        status: String,
        region: String,
        sizeSlug: String,
        vcpus: Int,
        memoryMB: Int,
        ipv4: String?,
        createdAt: String
    ) {
        self.provider = provider
        self.id = id
        self.name = name
        self.status = status
        self.region = region
        self.sizeSlug = sizeSlug
        self.vcpus = vcpus
        self.memoryMB = memoryMB
        self.ipv4 = ipv4
        self.createdAt = createdAt
    }
}

public typealias DropletSummary = ServerSummary

/// Account resources fetched from a cloud provider once authenticated.
public struct ServerCatalog: Equatable, Sendable {
    public var sizes: [ServerSize]
    public var regions: [ServerRegion]
    public var sshKeys: [ServerSSHKey]
    public var servers: [ServerSummary]

    public var droplets: [ServerSummary] {
        get { servers }
        set { servers = newValue }
    }

    public init(
        sizes: [ServerSize] = [],
        regions: [ServerRegion] = ServerRegion.defaults,
        sshKeys: [ServerSSHKey] = [],
        servers: [ServerSummary] = []
    ) {
        self.sizes = sizes
        self.regions = regions
        self.sshKeys = sshKeys
        self.servers = servers
    }
}

public typealias DigitalOceanCatalog = ServerCatalog

/// ACP coding agents installed automatically on the server.
public enum CodingAgentChoice: String, CaseIterable, Identifiable, Codable, Sendable {
    case claude
    case codex
    case opencode
    case gemini
    case copilot
    case pi
    case kimi

    public var id: String { rawValue }

    public var label: String {
        switch self {
        case .claude: "Claude Code"
        case .codex: "Codex"
        case .opencode: "OpenCode"
        case .gemini: "Gemini CLI"
        case .copilot: "Copilot"
        case .pi: "Pi"
        case .kimi: "Kimi Code"
        }
    }
}

/// Public server bootstrap metadata returned once over Let's Encrypt HTTPS.
public struct ServerBootstrapInfo: Codable, Equatable, Sendable {
    public let computer: String
    public let relay: String
    public let fingerprint: String
    public let route: String
    public let identity: String
    public let relays: [String]
    public let device: String?

    public init(
        computer: String,
        relay: String,
        fingerprint: String,
        route: String,
        identity: String,
        relays: [String],
        device: String?
    ) {
        self.computer = computer
        self.relay = relay
        self.fingerprint = fingerprint
        self.route = route
        self.identity = identity
        self.relays = relays
        self.device = device
    }
}

public enum BootstrapStepState: String, Codable, Equatable, Sendable {
    case pending
    case running
    case done
    case failed
    case unknown

    public init(from decoder: Decoder) throws {
        let raw = try decoder.singleValueContainer().decode(String.self)
        self = Self(rawValue: raw) ?? .unknown
    }
}

public struct BootstrapStep: Codable, Equatable, Identifiable, Sendable {
    public let id: String
    public let label: String
    public let state: BootstrapStepState

    public init(id: String, label: String, state: BootstrapStepState) {
        self.id = id
        self.label = label
        self.state = state
    }
}

public struct ServerBootstrapStatus: Codable, Equatable, Sendable {
    public let phase: String
    public let message: String
    public let progress: Int
    public let steps: [BootstrapStep]
    public let error: String?

    public init(
        phase: String,
        message: String = "",
        progress: Int = 0,
        steps: [BootstrapStep] = [],
        error: String? = nil
    ) {
        self.phase = phase
        self.message = message
        self.progress = progress
        self.steps = steps
        self.error = error
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.phase = try container.decode(String.self, forKey: .phase)
        self.message = try container.decodeIfPresent(String.self, forKey: .message) ?? ""
        self.progress = try container.decodeIfPresent(Int.self, forKey: .progress) ?? 0
        self.steps = try container.decodeIfPresent([BootstrapStep].self, forKey: .steps) ?? []
        self.error = try container.decodeIfPresent(String.self, forKey: .error)
    }
}

/// Named step shown while deploying a Sheprd server.
public enum ServerDeployStep: Equatable, Sendable {
    case creatingServer(provider: ServerProvider)
    case waitingForIP(name: String)
    case bootingAndInstalling(ip: String, relayURL: String, status: ServerBootstrapStatus? = nil)
    case waitingForServer(ip: String, relayURL: String, status: ServerBootstrapStatus? = nil)
    case connecting

    public var bootstrapStatus: ServerBootstrapStatus? {
        switch self {
        case let .bootingAndInstalling(_, _, status), let .waitingForServer(_, _, status):
            status
        default:
            nil
        }
    }

    public var title: String {
        if let msg = bootstrapStatus?.message.trimmingCharacters(in: .whitespacesAndNewlines), !msg.isEmpty {
            return msg
        }
        switch self {
        case let .creatingServer(provider):
            return "Creating \(provider.displayName) \(provider.instanceNoun)…"
        case let .waitingForIP(name):
            return "Waiting for \(name) public IP…"
        case let .bootingAndInstalling(ip, _, _):
            return "Installing Sheprd & relay on \(ip)…"
        case .waitingForServer:
            return "Relay is online — finishing Sheprd startup…"
        case .connecting:
            return "Saving encrypted tunnel & connecting…"
        }
    }

    public var progress: Double {
        switch self {
        case .creatingServer:
            return 0.14
        case .waitingForIP:
            return 0.28
        case let .bootingAndInstalling(_, _, status):
            if let status {
                return 0.30 + 0.62 * (Double(min(max(status.progress, 0), 100)) / 100.0)
            }
            return 0.42
        case let .waitingForServer(_, _, status):
            if let status {
                return max(0.75, 0.30 + 0.62 * (Double(min(max(status.progress, 0), 100)) / 100.0))
            }
            return 0.82
        case .connecting:
            return 0.94
        }
    }
}
