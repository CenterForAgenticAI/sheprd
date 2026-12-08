-- VS Code-style colored file and folder icons for the Details panel, with
-- optional Material Icon Theme PNG/SVG overrides when installed.

type Props = {
	name: string?,
	path: string?,
	dir: boolean?,
	open: boolean?,
	root: boolean?,
	ignored: boolean?,
	material: any,
	size: string?,
}

local MATERIAL_EXT: { [string]: string } = {
	adoc = "asciidoc.png", asm = "assembly.png", astro = "astro.png", bash = "console.png",
	c = "c.png", cc = "cpp.png", cjs = "javascript.png", cpp = "cpp.png", cs = "csharp.png",
	css = "css.png", csv = "table.png", cxx = "cpp.png", dart = "dart.png", diff = "diff.png",
	ex = "elixir.png", exs = "elixir.png", fish = "console.png", gif = "image.png", go = "go.png",
	gql = "graphql.png", graphql = "graphql.png", h = "h.png", hpp = "hpp.png", html = "html.png",
	java = "java.png", js = "javascript.png", json = "json.png", jsonc = "json.png", jsx = "react.png",
	kt = "kotlin.png", lua = "lua.png", luau = "luau.png", md = "markdown.png", mdx = "mdx.png",
	mjs = "javascript.png", mp3 = "audio.png", mp4 = "video.png", pdf = "pdf.png", php = "php.png",
	plist = "xml.png", png = "image.png", ps1 = "powershell.png", py = "python.png", rb = "ruby.png",
	rs = "rust.png", rst = "markdown.png", sass = "sass.png", scss = "sass.png", sh = "console.png",
	sql = "database.png", svelte = "svelte.png", svg = "svg.png", swift = "swift.png", toml = "toml.png",
	ts = "typescript.png", tsx = "react_ts.png", txt = "document.png", vue = "vue.png", wasm = "webassembly.png",
	xml = "xml.png", yaml = "yaml.png", yml = "yaml.png", zig = "zig.png", zip = "zip.png", zsh = "console.png",
}

local MATERIAL_FILES: { [string]: string } = {
	[".env"] = "tune.png", [".env.local"] = "tune.png", [".gitignore"] = "git.png",
	[".gitmodules"] = "git.png", ["agents.md"] = "agent.png", ["changelog.md"] = "changelog.png",
	["dockerfile"] = "docker.png", ["go.mod"] = "go-mod.png", ["go.sum"] = "go-mod.png",
	["license"] = "license.png", ["license.md"] = "license.png", ["makefile"] = "makefile.png",
	["package-lock.json"] = "nodejs.png", ["package.json"] = "nodejs.png", ["pnpm-lock.yaml"] = "pnpm.png",
	["pyproject.toml"] = "python-misc.png", ["readme"] = "readme.png", ["readme.md"] = "readme.png",
	["requirements.txt"] = "python-misc.png", ["tsconfig.json"] = "tsconfig.png", ["yarn.lock"] = "yarn.png",
}

-- Folder colors & icons by lowercase folder name (VS Code / Material palette,
-- balanced for readability on both dark and light themes).
local FOLDER_DEFAULT = "#5b9bd5"
local FOLDER_OPEN = "#6ea8e5"

local FOLDERS: { [string]: { string } } = {
	-- Source & core
	src = { "folder", "#4db870" },
	source = { "folder", "#4db870" },
	lib = { "folder", "#4db870" },
	core = { "folder", "#4db870" },
	app = { "folder", "#4db870" },
	-- Rust crates & packages
	crates = { "folder", "#de7c42" },
	packages = { "folder", "#de7c42" },
	pkgs = { "folder", "#de7c42" },
	modules = { "folder", "#de7c42" },
	workspace = { "folder", "#de7c42" },
	workspaces = { "folder", "#de7c42" },
	-- Tests & specs
	tests = { "folder", "#2bb39e" },
	test = { "folder", "#2bb39e" },
	__tests__ = { "folder", "#2bb39e" },
	spec = { "folder", "#2bb39e" },
	specs = { "folder", "#2bb39e" },
	e2e = { "folder", "#2bb39e" },
	conformance = { "folder", "#2bb39e" },
	-- Documentation
	docs = { "folder", "#429bf5" },
	doc = { "folder", "#429bf5" },
	documentation = { "folder", "#429bf5" },
	guides = { "folder", "#429bf5" },
	notes = { "folder", "#429bf5" },
	wiki = { "folder", "#429bf5" },
	-- Scripts & tooling
	scripts = { "folder", "#74b54a" },
	bin = { "folder", "#74b54a" },
	tools = { "folder", "#74b54a" },
	hack = { "folder", "#74b54a" },
	ci = { "folder", "#74b54a" },
	-- Assets & media
	assets = { "folder", "#a86ed9" },
	images = { "folder", "#a86ed9" },
	img = { "folder", "#a86ed9" },
	icons = { "folder", "#a86ed9" },
	media = { "folder", "#a86ed9" },
	public = { "folder", "#a86ed9" },
	static = { "folder", "#a86ed9" },
	fonts = { "folder", "#a86ed9" },
	screenshots = { "folder", "#a86ed9" },
	-- Git & forges
	[".git"] = { "folder-git-2", "#e45b3e" },
	[".github"] = { "folder-git-2", "#e45b3e" },
	[".gitlab"] = { "folder-git-2", "#e45b3e" },
	[".githooks"] = { "folder-git-2", "#e45b3e" },
	-- Mobile & platform
	ios = { "folder", "#eb6b44" },
	macos = { "folder", "#eb6b44" },
	apple = { "folder", "#eb6b44" },
	darwin = { "folder", "#eb6b44" },
	swift = { "folder", "#eb6b44" },
	android = { "folder", "#68b84a" },
	kotlin = { "folder", "#a36ce0" },
	gradle = { "folder", "#56a862" },
	-- Config & settings
	config = { "folder", "#2faed6" },
	configs = { "folder", "#2faed6" },
	configuration = { "folder", "#2faed6" },
	[".config"] = { "folder", "#2faed6" },
	settings = { "folder", "#2faed6" },
	etc = { "folder", "#2faed6" },
	-- UI & components
	components = { "folder", "#df9e38" },
	ui = { "folder", "#df9e38" },
	views = { "folder", "#df9e38" },
	widgets = { "folder", "#df9e38" },
	layouts = { "folder", "#df9e38" },
	pages = { "folder", "#df9e38" },
	screens = { "folder", "#df9e38" },
	templates = { "folder", "#df9e38" },
	-- Mods, plugins & agents
	mods = { "folder", "#9b6be0" },
	plugins = { "folder", "#9b6be0" },
	extensions = { "folder", "#9b6be0" },
	providers = { "folder", "#9b6be0" },
	skills = { "folder", "#9b6be0" },
	[".agents"] = { "folder", "#9b6be0" },
	[".claude"] = { "folder", "#d97757" },
	-- Build outputs & vendored dependencies
	node_modules = { "folder", "#848b96" },
	vendor = { "folder", "#848b96" },
	third_party = { "folder", "#848b96" },
	deps = { "folder", "#848b96" },
	target = { "folder", "#848b96" },
	dist = { "folder", "#848b96" },
	build = { "folder", "#848b96" },
	out = { "folder", "#848b96" },
	output = { "folder", "#848b96" },
	[".next"] = { "folder", "#848b96" },
	[".cache"] = { "folder", "#848b96" },
	deriveddata = { "folder", "#848b96" },
	coverage = { "folder", "#848b96" },
	-- Data, APIs, infra & misc
	migrations = { "folder", "#d9a72e" },
	db = { "folder", "#d9a72e" },
	database = { "folder", "#d9a72e" },
	sql = { "folder", "#d9a72e" },
	prisma = { "folder", "#d9a72e" },
	proto = { "folder", "#3eb2c4" },
	api = { "folder", "#3eb2c4" },
	protocol = { "folder", "#3eb2c4" },
	types = { "folder", "#3eb2c4" },
	schemas = { "folder", "#3eb2c4" },
	styles = { "folder", "#c763b6" },
	themes = { "folder", "#c763b6" },
	hooks = { "folder", "#7788dc" },
	utils = { "folder", "#7788dc" },
	helpers = { "folder", "#7788dc" },
	common = { "folder", "#7788dc" },
	shared = { "folder", "#7788dc" },
	internal = { "folder", "#7788dc" },
	examples = { "folder", "#dc884a" },
	demo = { "folder", "#dc884a" },
	demos = { "folder", "#dc884a" },
	fixtures = { "folder", "#dc884a" },
	benches = { "folder", "#dc884a" },
	nix = { "folder", "#5277c3" },
	docker = { "folder", "#3994db" },
	infra = { "folder", "#3994db" },
	deploy = { "folder", "#3994db" },
	packaging = { "folder", "#3994db" },
	security = { "folder", "#db5868" },
}

-- Special filenames (matched case-insensitively before extension lookup).
local FILE_BY_NAME: { [string]: { string } } = {
	["cargo.toml"] = { "settings-2", "#de6e3c" },
	["cargo.lock"] = { "lock", "#de6e3c" },
	["rust-toolchain.toml"] = { "sliders-horizontal", "#de6e3c" },
	["rustfmt.toml"] = { "sliders-horizontal", "#de6e3c" },
	["clippy.toml"] = { "sliders-horizontal", "#de6e3c" },
	["deny.toml"] = { "sliders-horizontal", "#de6e3c" },
	["dockerfile"] = { "layers", "#2496ed" },
	["containerfile"] = { "layers", "#2496ed" },
	[".dockerignore"] = { "layers", "#2496ed" },
	["docker-compose.yml"] = { "layers", "#2496ed" },
	["docker-compose.yaml"] = { "layers", "#2496ed" },
	["compose.yml"] = { "layers", "#2496ed" },
	["compose.yaml"] = { "layers", "#2496ed" },
	["makefile"] = { "terminal", "#5bb34b" },
	["gnumakefile"] = { "terminal", "#5bb34b" },
	["cmakelists.txt"] = { "terminal", "#5bb34b" },
	["justfile"] = { "terminal", "#5bb34b" },
	[".justfile"] = { "terminal", "#5bb34b" },
	["package.json"] = { "settings-2", "#7ab547" },
	["package-lock.json"] = { "lock", "#7ab547" },
	["yarn.lock"] = { "lock", "#2c8ebb" },
	["pnpm-lock.yaml"] = { "lock", "#e69c24" },
	["pnpm-workspace.yaml"] = { "settings-2", "#e69c24" },
	["bun.lock"] = { "lock", "#d9a96c" },
	["bun.lockb"] = { "lock", "#d9a96c" },
	["tsconfig.json"] = { "settings-2", "#3178c6" },
	["jsconfig.json"] = { "settings-2", "#d9b426" },
	[".gitignore"] = { "git-branch", "#e45b3e" },
	[".gitattributes"] = { "git-branch", "#e45b3e" },
	[".gitmodules"] = { "git-branch", "#e45b3e" },
	[".gitkeep"] = { "git-branch", "#e45b3e" },
	[".mailmap"] = { "git-branch", "#e45b3e" },
	[".env"] = { "sliders-horizontal", "#d9b438" },
	["readme"] = { "book-open", "#42a5f5" },
	["readme.md"] = { "book-open", "#42a5f5" },
	["readme.txt"] = { "book-open", "#42a5f5" },
	["readme.rst"] = { "book-open", "#42a5f5" },
	["changelog"] = { "history", "#42a5f5" },
	["changelog.md"] = { "history", "#42a5f5" },
	["changes.md"] = { "history", "#42a5f5" },
	["contributing.md"] = { "book-open", "#4db870" },
	["agents.md"] = { "bot", "#9b6be0" },
	["claude.md"] = { "agent-claude", "#d97757" },
	["gemini.md"] = { "agent-gemini", "#4e8df5" },
	["license"] = { "shield", "#cfa634" },
	["license.md"] = { "shield", "#cfa634" },
	["license.txt"] = { "shield", "#cfa634" },
	["copying"] = { "shield", "#cfa634" },
	["notice"] = { "shield", "#cfa634" },
	["notice.md"] = { "shield", "#cfa634" },
	["security.md"] = { "shield", "#db5868" },
	["codeowners"] = { "users", "#9b6be0" },
	["go.mod"] = { "settings-2", "#00add8" },
	["go.sum"] = { "lock", "#00add8" },
	["pyproject.toml"] = { "settings-2", "#4b8bbe" },
	["requirements.txt"] = { "settings-2", "#4b8bbe" },
	["pipfile"] = { "settings-2", "#4b8bbe" },
	["setup.py"] = { "settings-2", "#4b8bbe" },
	["setup.cfg"] = { "settings-2", "#4b8bbe" },
	["gemfile"] = { "diamond", "#cc342d" },
	["gemfile.lock"] = { "lock", "#cc342d" },
	["rakefile"] = { "diamond", "#cc342d" },
	["flake.nix"] = { "settings-2", "#5277c3" },
	["flake.lock"] = { "lock", "#5277c3" },
	["default.nix"] = { "settings-2", "#5277c3" },
	["shell.nix"] = { "settings-2", "#5277c3" },
	["build.gradle"] = { "settings-2", "#56a862" },
	["build.gradle.kts"] = { "settings-2", "#56a862" },
	["settings.gradle"] = { "settings-2", "#56a862" },
	["settings.gradle.kts"] = { "settings-2", "#56a862" },
	["gradlew"] = { "terminal", "#56a862" },
	["podfile"] = { "settings-2", "#f05138" },
	["podfile.lock"] = { "lock", "#f05138" },
	["package.swift"] = { "settings-2", "#f05138" },
	[".editorconfig"] = { "sliders-horizontal", "#8d96a6" },
	[".prettierrc"] = { "sliders-horizontal", "#c763b6" },
	[".prettierrc.json"] = { "sliders-horizontal", "#c763b6" },
	[".eslintrc"] = { "sliders-horizontal", "#7788dc" },
	[".eslintrc.json"] = { "sliders-horizontal", "#7788dc" },
	["cliff.toml"] = { "sliders-horizontal", "#d4894a" },
	["taplo.toml"] = { "sliders-horizontal", "#d4894a" },
	["mise.toml"] = { "sliders-horizontal", "#9b6be0" },
}

-- File extension lookup (lowercase).
local FILE_BY_EXT: { [string]: { string } } = {
	-- Rust
	rs = { "code", "#de6e3c" },
	-- TypeScript / JavaScript
	ts = { "code", "#3178c6" },
	mts = { "code", "#3178c6" },
	cts = { "code", "#3178c6" },
	tsx = { "code", "#29a8df" },
	js = { "code", "#d9b426" },
	mjs = { "code", "#d9b426" },
	cjs = { "code", "#d9b426" },
	jsx = { "code", "#29a8df" },
	-- Python
	py = { "code", "#4b8bbe" },
	pyi = { "code", "#4b8bbe" },
	pyw = { "code", "#4b8bbe" },
	-- Lua / Luau
	lua = { "moon", "#5c7cfa" },
	luau = { "moon", "#5c7cfa" },
	-- Swift / Kotlin / Go
	swift = { "code", "#f05138" },
	kt = { "code", "#a36ce0" },
	kts = { "code", "#a36ce0" },
	go = { "code", "#00add8" },
	-- C / C++ / Headers
	c = { "cpu", "#5c85c4" },
	cpp = { "cpu", "#4a7fd4" },
	cc = { "cpu", "#4a7fd4" },
	cxx = { "cpu", "#4a7fd4" },
	h = { "cpu", "#7b8fd9" },
	hpp = { "cpu", "#7b8fd9" },
	hh = { "cpu", "#7b8fd9" },
	m = { "cpu", "#5c85c4" },
	mm = { "cpu", "#4a7fd4" },
	-- Other languages
	java = { "coffee", "#d47d38" },
	cs = { "code", "#689f38" },
	dart = { "code", "#00b4ab" },
	rb = { "diamond", "#cc342d" },
	erb = { "diamond", "#cc342d" },
	php = { "code", "#777bb3" },
	ex = { "code", "#9d68c8" },
	exs = { "code", "#9d68c8" },
	heex = { "code", "#9d68c8" },
	zig = { "zap", "#e8a238" },
	asm = { "cpu", "#c76850" },
	s = { "cpu", "#c76850" },
	wasm = { "cpu", "#7c6be6" },
	wat = { "cpu", "#7c6be6" },
	nix = { "settings-2", "#5277c3" },
	wit = { "plug", "#4fb3cf" },
	-- Config & structured data
	json = { "code", "#cfb034" },
	jsonc = { "code", "#cfb034" },
	json5 = { "code", "#cfb034" },
	toml = { "settings-2", "#d4894a" },
	yaml = { "sliders-horizontal", "#d95b5b" },
	yml = { "sliders-horizontal", "#d95b5b" },
	xml = { "code", "#e07b39" },
	plist = { "code", "#e07b39" },
	xaml = { "code", "#e07b39" },
	pbxproj = { "code", "#e07b39" },
	xcconfig = { "sliders-horizontal", "#eb6b44" },
	ini = { "sliders-horizontal", "#8c9bb0" },
	cfg = { "sliders-horizontal", "#8c9bb0" },
	conf = { "sliders-horizontal", "#8c9bb0" },
	properties = { "sliders-horizontal", "#8c9bb0" },
	env = { "sliders-horizontal", "#d9b438" },
	csv = { "layout-grid", "#4db870" },
	tsv = { "layout-grid", "#4db870" },
	graphql = { "plug", "#e04fa0" },
	gql = { "plug", "#e04fa0" },
	proto = { "plug", "#3eb2c4" },
	-- Docs & text
	md = { "book-open", "#42a5f5" },
	mdx = { "book-open", "#42a5f5" },
	markdown = { "book-open", "#42a5f5" },
	rst = { "book-open", "#42a5f5" },
	adoc = { "book-open", "#42a5f5" },
	txt = { "file-text", "#8d96a6" },
	log = { "file-text", "#8d96a6" },
	pdf = { "file-text", "#e05252" },
	diff = { "git-compare", "#4db870" },
	patch = { "git-compare", "#4db870" },
	ftl = { "globe", "#48a9c5" },
	-- Shell & scripts
	sh = { "terminal", "#5bb34b" },
	bash = { "terminal", "#5bb34b" },
	zsh = { "terminal", "#5bb34b" },
	fish = { "terminal", "#5bb34b" },
	ksh = { "terminal", "#5bb34b" },
	bat = { "terminal", "#5bb34b" },
	cmd = { "terminal", "#5bb34b" },
	ps1 = { "terminal", "#4488d9" },
	psm1 = { "terminal", "#4488d9" },
	psd1 = { "terminal", "#4488d9" },
	-- Web
	html = { "globe", "#e45a36" },
	htm = { "globe", "#e45a36" },
	css = { "palette", "#4294e3" },
	scss = { "palette", "#cf649a" },
	sass = { "palette", "#cf649a" },
	less = { "palette", "#4294e3" },
	vue = { "code", "#42b883" },
	svelte = { "code", "#ff5226" },
	astro = { "rocket", "#e35d3b" },
	-- Images & media
	svg = { "image", "#a86ed9" },
	png = { "image", "#a86ed9" },
	jpg = { "image", "#a86ed9" },
	jpeg = { "image", "#a86ed9" },
	gif = { "image", "#a86ed9" },
	webp = { "image", "#a86ed9" },
	ico = { "image", "#a86ed9" },
	bmp = { "image", "#a86ed9" },
	avif = { "image", "#a86ed9" },
	icns = { "image", "#a86ed9" },
	mp3 = { "headphones", "#d96690" },
	wav = { "headphones", "#d96690" },
	ogg = { "headphones", "#d96690" },
	flac = { "headphones", "#d96690" },
	m4a = { "headphones", "#d96690" },
	mp4 = { "play", "#d96b43" },
	mov = { "play", "#d96b43" },
	webm = { "play", "#d96b43" },
	mkv = { "play", "#d96b43" },
	-- Databases
	sql = { "database", "#dca432" },
	sqlite = { "database", "#dca432" },
	sqlite3 = { "database", "#dca432" },
	db = { "database", "#dca432" },
	prisma = { "database", "#3eb2c4" },
	-- Security, locks & archives
	lock = { "lock", "#949ca8" },
	sum = { "lock", "#949ca8" },
	pem = { "key-round", "#dca432" },
	key = { "key-round", "#dca432" },
	pub = { "key-round", "#dca432" },
	crt = { "key-round", "#dca432" },
	cert = { "key-round", "#dca432" },
	zip = { "file-archive", "#c48a47" },
	tar = { "file-archive", "#c48a47" },
	gz = { "file-archive", "#c48a47" },
	tgz = { "file-archive", "#c48a47" },
	bz2 = { "file-archive", "#c48a47" },
	xz = { "file-archive", "#c48a47" },
	["7z"] = { "file-archive", "#c48a47" },
	rar = { "file-archive", "#c48a47" },
	dmg = { "file-archive", "#c48a47" },
	deb = { "file-archive", "#c48a47" },
	rpm = { "file-archive", "#c48a47" },
	apk = { "file-archive", "#68b84a" },
	ipa = { "file-archive", "#eb6b44" },
}

local FILE_DEFAULT: { string } = { "file", "#8d96a6" }

local function basename(raw: string): string
	local trimmed = string.gsub(raw, "[/\\]+$", "")
	local lower = string.lower(trimmed)
	return string.match(lower, "([^/\\]+)$") or lower
end

local function material_file(path: string, material: any): string?
	if not material or not material.icons or not material.dir then
		return nil
	end
	local base = basename(path)
	local ext = string.match(base, "%.([^.]+)$") or ""
	local icon = MATERIAL_FILES[base] or MATERIAL_EXT[ext]
	return if icon and material.icons[icon] then `{material.dir}/{icon}` else nil
end

local function material_folder(name: string?, open: boolean, material: any): string?
	local folders = material and material.folders
	if not folders or not material.dir then
		return nil
	end
	local index = if name and folders.names then folders.names[string.lower(name)] else nil
	local pair = if index and folders.styles then folders.styles[index] else folders.root
	local icons = pair or folders.default or {}
	local icon = icons[if open then 2 else 1]
	return if icon then `{material.dir}/{icon}` else nil
end

local function resolve_folder(name: string?, open: boolean, root: boolean): (string, string)
	if not root and name then
		local entry = FOLDERS[basename(name)]
		if entry then
			local icon = if open and entry[1] == "folder" then "folder-open" else entry[1]
			return icon, entry[2]
		end
	end
	if open then
		return "folder-open", FOLDER_OPEN
	end
	return "folder", FOLDER_DEFAULT
end

local function resolve_file(raw: string): (string, string)
	local base = basename(raw)
	local known = FILE_BY_NAME[base]
	if not known then
		if string.sub(base, 1, 5) == ".env." then
			known = FILE_BY_NAME[".env"]
		elseif string.sub(base, 1, 11) == "dockerfile." then
			known = FILE_BY_NAME["dockerfile"]
		else
			local ext = string.match(base, "%.([^.]+)$")
			known = if ext then FILE_BY_EXT[ext] else nil
		end
	end
	local entry = known or FILE_DEFAULT
	return entry[1], entry[2]
end

return component {
	title = "Sheprd File Icon",
	category = "Sheprd",
	icon = "folder",
	description = "VS Code-style colored file and folder icons with optional Material Icon Theme override.",
	when = "Beside a file or folder row in the Details panel's Files and Git Changes lists.",
	props = {
		["name"] = "the file or folder name",
		["path"] = "the relative or full path (used when name is omitted)",
		["dir"] = "whether the entry is a directory",
		["open"] = "whether the folder is shown open (e.g. parent folder)",
		["root"] = "whether to use the root/generic folder icon rather than a named folder match",
		["ignored"] = "dim the icon for gitignored entries",
		["material"] = "`app.material`, when an optional Material Icon Theme pack is installed",
		["size"] = "icon size token (default \"small\")",
	},
	example = { name = "main.rs", dir = false },

	build = function(props: Props)
		local dim = props.ignored == true
		local material = props.material
		if props.dir then
			local folder_name = if props.root then nil else (props.name or props.path)
			local src = material_folder(folder_name, props.open == true, material)
			if src then
				return ui.image {
					src = src,
					fit = "contain",
					width = 16,
					height = 16,
					style = if dim then { opacity = 0.5 } else nil,
				}
			end
			local icon_name, color = resolve_folder(props.name or props.path, props.open == true, props.root == true)
			return ui.icon {
				icon_name :: any,
				size = (props.size or "small") :: any,
				style = { color = color, opacity = if dim then 0.55 else nil },
			}
		end

		local target = props.path or props.name or ""
		local src = material_file(target, material)
		if src then
			return ui.image {
				src = src,
				fit = "contain",
				width = 16,
				height = 16,
				style = if dim then { opacity = 0.5 } else nil,
			}
		end
		local icon_name, color = resolve_file(props.name or target)
		return ui.icon {
			icon_name :: any,
			size = (props.size or "small") :: any,
			style = { color = color, opacity = if dim then 0.55 else nil },
		}
	end,
}
