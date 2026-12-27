# Тексты собственных диагностических карточек конфигурации приложения, по одной
# строке: что эта сборка проигнорировала в config-gpui.local.toml и какие шрифты
# не удалось использовать. Имена файлов и ключи конфигурации оставлены как есть.

# $keys перечисляет неизвестные ключи конфигурации через
# запятую; $more считает ключи, не попавшие в список.
config-diagnostic-unknown-keys =
    { $more ->
        [0] config-gpui.local.toml: неизвестные ключи { $keys } проигнорированы
       *[other] config-gpui.local.toml: неизвестные ключи { $keys } и ещё { $more } проигнорированы
    }
config-diagnostic-sidebar-gap = config-gpui.local.toml: layout.sidebar_gap устарел; используйте terminal.padding_x
# $fonts перечисляет настроенные семейства шрифтов, каждое в кавычках, через
# запятую; $more считает те, что не попали в список.
config-diagnostic-missing-fonts =
    { $more ->
        [0] Настроенные шрифты не установлены: { $fonts }
       *[other] Настроенные шрифты не установлены: { $fonts } и ещё { $more }
    }
# $family — семейство шрифтов; $weight — его настроенная насыщенность так, как её
# называет конфигурация, например "medium (500)" или "450".
config-diagnostic-missing-weight = У "{ $family }" нет начертания { $weight }; используется ближайшая насыщенность

# Уведомление, которое показывается, когда промпт рисует иконку, которой нет ни
# в одном установленном шрифте. Шрифты никогда не поставляются вместе с
# приложением; уведомление говорит, как установить нужный.
config-diagnostic-icon-font = Для иконок промпта нужен Nerd Font, а он не установлен.
# На macOS, над командой Homebrew, которую показывает и копирует карточка.
config-diagnostic-icon-font-homebrew = Установите его через Homebrew и перезапустите Sheprd:
# В остальных случаях. "Symbols Nerd Font Mono" — название шрифта.
config-diagnostic-icon-font-download = Установите Symbols Nerd Font Mono с nerdfonts.com и перезапустите Sheprd.

# [code] token_file, файл с токеном подключения сервера VS Code.
# "mode", "start", "url", "token_file" и "?tkn=" оставлены как есть.
config-diagnostic-code-token-start = config-gpui.local.toml: [code] token_file игнорируется при mode = "start", где Sheprd создаёт токен сам
config-diagnostic-code-token-replaced = config-gpui.local.toml: [code] url содержит ?tkn=, который заменяет token_file
# $path — файл токена; $reason — почему чтение не удалось, словами системы.
config-diagnostic-code-token-unreadable = config-gpui.local.toml: [code] token_file { $path } не читается: { $reason }
# $path — файл токена.
config-diagnostic-code-token-invalid = config-gpui.local.toml: [code] token_file { $path } не содержит токена подключения
