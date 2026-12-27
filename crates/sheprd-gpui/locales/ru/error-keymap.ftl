# Сочетания клавиш, которые не удалось использовать. keybindings и pane_keys —
# таблицы конфига; cmd, ctrl, alt и fn — имена клавиш-модификаторов.
# $keystroke — клавиша, как её пишет конфиг, в кавычках, например "cmd-t".
# $command — имя команды в конфиге, например new_tab.

# prefix- начинает префиксную аккордную комбинацию в конфиге.
error-keymap-chord-without-key = keybindings.{ $command }: prefix- требует клавишу, вводимую после префикса
# $first и $second — имена команд.
error-keymap-duplicate-keystroke = keybindings: { $keystroke } привязана и к { $first }, и к { $second }
error-keymap-duplicate-pane-key = pane_keys: { $keystroke } указана дважды
error-keymap-empty-pane-key-text = pane_keys.{ $keystroke }: text: нужно что-то отправить
error-keymap-invalid-keystroke = keybindings.{ $command }: недопустимое сочетание { $keystroke }
error-keymap-invalid-pane-key = pane_keys: недопустимое сочетание { $keystroke }
error-keymap-keystroke-without-modifier = keybindings.{ $command }: { $keystroke } требует модификатор cmd, ctrl, alt или fn, чтобы ввод всё равно доходил до терминала
error-keymap-pane-key-bound = pane_keys: { $keystroke } также привязана к keybindings.{ $command }
# $limit — размер в байтах.
error-keymap-pane-key-text-too-long = pane_keys.{ $keystroke }: текст может быть не длиннее { $limit } байт
error-keymap-pane-key-without-modifier = pane_keys: { $keystroke } требует модификатор cmd, ctrl, alt или fn, чтобы ввод всё равно доходил до терминала
error-keymap-too-many-keystrokes = keybindings.{ $command } должен содержать не более 8 сочетаний
# $limit — больше всего клавиш, которые может содержать таблица.
error-keymap-too-many-pane-keys = pane_keys должен содержать не более { $limit } сочетаний
error-keymap-unknown-keybinding = keybindings.{ $command } не является командой; см. список keybindings в config-gpui.toml
# $from — нажатая клавиша, $to — клавиша, которая была бы отправлена в панель, обе в кавычках.
error-keymap-unsendable-pane-key = pane_keys.{ $from }: панель не может получить { $to }

# Сочетания клавиш, которые публикует хост. [keys] — таблица в них.
error-keymap-daemon-missing = хост не опубликовал свои сочетания клавиш
error-keymap-daemon-no-keys = в сочетаниях клавиш хоста нет таблицы [keys]
# $error — текст парсера TOML.
error-keymap-daemon-parse = сочетания клавиш хоста не являются корректным TOML: { $error }
# $max — размер в байтах.
error-keymap-daemon-too-large = сочетания клавиш хоста превышают { $max } байт
