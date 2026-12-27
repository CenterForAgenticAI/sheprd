# Короткие уведомления главного окна: всплывающие сообщения над терминалом,
# ошибки строки состояния, карточки диагностики конфигурации и предложение
# установить skill агента.

# Запрос к демону, который не удалось отправить. $operation называет его,
# как window-notices-navigate или как имя метода демона, а $error объясняет причину.
window-notices-request-failed = { $operation }: { $error }
# Перемещение фокуса в рабочее пространство, вкладку или панель.
window-notices-navigate = Переход
window-notices-recent-panes-needs-surface = Для «Недавняя панель» нужен более новый демон Herdr.
window-notices-annotate-pages-unsupported = Аннотирование страниц поддерживается только в macOS, Windows или Linux на X11
window-notices-scrollback-needs-newer = Для открытия буфера прокрутки нужен более новый демон Herdr
window-notices-clear-needs-newer = Для «Очистить панель» нужен более новый демон Herdr.
window-notices-move-tabs-needs-newer = Для перемещения вкладок нужен более новый демон Herdr.
# Запрос прокрутки вниз для панели, указанной в строке списка агентов,
# когда панель уже показана; $error объясняет, почему запрос не отправлен.
window-notices-scroll-bottom-failed = Прокрутка вниз не отправлена: { $error }

# Skill агента: установлен туда, где его ищет один агент ($path), или туда,
# где ищут несколько ($count мест).
window-notices-skill-installed-at = Навык браузера установлен в { $path }
window-notices-skill-installed-places =
    { $count ->
        [one] Навык браузера установлен в { $count } месте
        [few] Навык браузера установлен в { $count } местах
       *[other] Навык браузера установлен в { $count } местах
    }
# Одноразовое предложение установить навыки агента.
window-notices-skill-offer-title = Разрешить агентам показывать вам страницы?
window-notices-skill-offer-body = Агенты в ваших панелях могут открывать здесь страницы и HTML-черновики во вкладках браузера, читать заметки, которые вы на них закрепляете, писать автоматизации для вашего подтверждения и создавать моды, расширяющие это приложение. Навыки объясняют им, как это делать.
window-notices-skill-offer-detail = Установка записывает herdr-gpui-browser/SKILL.md, herdr-automations/SKILL.md, herdr-mods/SKILL.md и sheprd-review-services/SKILL.md (с его references и примером сервера) в ~/.claude/skills и ~/.agents/skills, если они существуют, и поддерживает их в актуальном состоянии. Навык с любым из этих имён, который вы написали сами, не трогается. Удалить их можно в любой момент в Настройках.
window-notices-skill-offer-install = Установить
window-notices-skill-offer-decline = Не сейчас
# Одноразовое предложение переименовать Herdr.app в Sheprd.app, как новая
# установка называет его. $from и $to — два пути.
window-notices-rename-offer-title = Переименовать Herdr в Sheprd?
window-notices-rename-offer-body = Это приложение установлено как { $from }. Новые установки называются { $to }. Переименовать и перезапустить?
window-notices-rename-offer-detail = Ваши терминалы продолжат работать, а настройки и входы останутся как есть. Старое имя будет сохранено как скрытая ссылка, поэтому скрипты, которые его используют, продолжат работать. Повторно спрашивать не будем.
window-notices-rename-offer-confirm = Переименовать и перезапустить
window-notices-rename-offer-decline = Не сейчас
# То же предложение для приложения, установленного через Homebrew, которое не
# может переименовать себя: показываются команды переустановки и копируются. $from — его путь.
window-notices-rename-homebrew-title = Herdr теперь называется Sheprd
window-notices-rename-homebrew-body = Это приложение было установлено через Homebrew как { $from }, поэтому старое имя сохраняется при каждом обновлении. Чтобы получить Sheprd.app, выполните эти команды в терминале, даже в этом:
window-notices-rename-homebrew-detail = Вы ничего не потеряете: удаление убирает только приложение. Настройки, входы, сохранённые вкладки и история сохранятся, а терминалы продолжат работать. Затем закройте Sheprd и откройте его снова из «Программы». Повторно спрашивать не будем.
window-notices-rename-homebrew-copy = Скопировать команды
window-notices-rename-commands-copied = Команды переустановки скопированы
# Переименование приложения не удалось; $error объясняет причину.
window-notices-rename-failed = Не удалось переименовать приложение: { $error }

# При входе в режим zen показывается, как выйти: по имени команды, если у неё
# нет сочетания клавиш, иначе по $key.
window-notices-zen-command = Режим zen: выполните «Переключить режим zen», чтобы выйти
window-notices-zen-key = Режим zen: { $key }, чтобы выйти
# Показывается один раз, когда перетаскивание попало в программу, которая сама обрабатывает мышь.
window-notices-shift-select = Удерживайте Shift и перетаскивайте, чтобы выделить текст

# Карточки диагностики конфигурации: метка собственных карточек приложения
# (карточка демона помечена именем устройства), чип скопированной команды
# и имя кнопки сворачивания для экранных дикторов.
window-notices-diagnostic-app = Sheprd
window-notices-diagnostic-copied = Команда скопирована
window-notices-diagnostic-full = Полное сообщение

# Восстановление контрольной точки завершилось в фоне: $branch — ветка
# рабочей копии, $error — причина ошибки.
window-notices-checkpoint-restored = Контрольная точка { $branch } восстановлена
window-notices-checkpoint-not-restored = Контрольная точка не восстановлена: { $error }
# $cause — то, что сообщили неудачные команды Git или рабочий процесс.
window-notices-checkpoint-not-restored-cause = Контрольная точка не восстановлена: { $error }: { $cause }

# Фоновый auto-pull перемотал одну или несколько локальных веток вперёд с remote.
window-notices-auto-pulled-branch = Получена ветка { $branch }
window-notices-auto-pulled-branches = { $count ->
        [one] Получена { $count } ветка
       [few] Получено ветки: { $count }
       [many] Получено веток: { $count }
       *[other] Получено веток: { $count }
    }

window-notices-cli-updated = Обновлён CLI { $agent }
window-notices-cli-updated-version = Обновлён CLI { $agent } ({ $version })
window-notices-clis-updated = { $count ->
        [one] Обновлён { $count } CLI агента
        [few] Обновлено { $count } CLI агента
        [many] Обновлено { $count } CLI агентов
       *[other] Обновлено { $count } CLI агентов
    }
