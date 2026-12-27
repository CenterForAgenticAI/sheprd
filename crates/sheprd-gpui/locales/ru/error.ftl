# Общие ошибки приложения, показываемые в окне, диалоге или уведомлении,
# часто внутри $error другого сообщения. $error — причина сбоя: собственное
# сообщение или текст от системы/парсера, сохраняется как есть. $path — файл
# или папка.

# $operation — операция с заметкой: create (создание папки) или write.
error-agent-context = { $operation ->
    [create] Не удалось создать заметку контекста агента для новой рабочей копии.
   *[write] Не удалось записать заметку контекста агента для новой рабочей копии.
}
error-bonjour = Не удалось выполнить поиск в локальной сети: { $error }
error-bundle-exists = { $path } уже существует; выберите другое имя файла
error-bundle-write = Не удалось записать { $path }: { $error }
# $cleanup — почему не удалось удалить наполовину записанный файл.
error-cleanup = { $error }; не удалось удалить { $path }: { $cleanup }
error-cloud-host-unsupported = Для облачных машин это пока недоступно.
error-code-file-unreadable = Этот файл отсутствует, больше 1 МиБ или не является UTF-8 текстом
error-connection-busy = Соединение занято. Попробуйте ещё раз.
error-connection-not-ready = Соединение не готово. Попробуйте ещё раз.
error-creation-busy = На этом устройстве ещё создаётся рабочее дерево. Повторите попытку, когда оно будет готово.
error-deletion-lookup = Не удалось найти рабочую копию. Закройте и снова откройте меню.
error-detached-head = HEAD в отсоединённом состоянии. Сначала переключитесь на ветку.
error-empty-tab-name = Введите имя вкладки.
error-empty-workspace-label = Метка рабочего пространства не должна быть пустой.
error-git-common-dir = Не удалось запустить git в { $path }: { $error }
# $key — ключ конфигурации, например token.
error-github-secret-in-config = [github] { $key } нельзя хранить в конфиге. Войдите из приложения или используйте GH_TOKEN / GITHUB_TOKEN.
error-image-animation-resize = Слишком большие GIF, WebP и анимированные PNG нельзя безопасно изменить в размере.
error-image-decode = Не удалось декодировать слишком большое изображение.
error-image-decode-limit = Изображение превышает лимит пикселей или декодированной памяти для изменения размера.
error-image-encode = Не удалось закодировать изображение после изменения размера.
# $operation — операция с файлом: open, inspect или read.
error-image-file = { $operation ->
    [open] Не удалось открыть локальный файл изображения.
    [inspect] Не удалось проверить локальный файл изображения.
   *[read] Не удалось прочитать локальный файл изображения.
}
error-image-file-type = Локальное изображение должно быть обычным файлом.
error-image-format = Изображения SVG из буфера обмена не поддерживаются. Используйте PNG, JPEG, GIF, WebP, BMP или TIFF.
error-image-input-too-large = Изображение превышает лимит входного размера для изменения размера ({ $limit } байт).
error-image-read-timeout = Время чтения локального изображения истекло (3 секунды).
error-image-size = Изображение не должно быть пустым.
error-image-too-large = Изображение превышает лимит загрузки Herdr ({ $limit } байт).
error-invalid-annotation = Страница сообщила о некорректной аннотации
error-invalid-branch-name = Некорректное имя ветки Git. Используйте имя вроде config-reload, без пробелов и специальных символов ref.
error-invalid-browser-tabs = Некорректные сохранённые вкладки браузера
error-invalid-browser-url = Вкладки браузера открывают только адреса http и https с хостом длиной не более 8 КиБ.
error-invalid-code-file = Вкладка кода должна указывать абсолютный путь к файлу без управляющих символов
error-invalid-external-url = Это не адрес со схемой, отличной от http, https и file, длиной не более 8 КиБ.
error-invalid-group-layouts = Некорректные сохранённые группы редактора
error-invalid-local-page = Локальные страницы должны быть обычным файлом в папке, которая не скрыта и не содержит ваш домашний каталог.
error-invalid-review-checkout = Сохранённая вкладка ревью указывает на рабочую копию, которая не является локальным абсолютным путём.
error-invalid-sidebar-width = некорректная ширина боковой панели
# sidebar_width_px — ключ конфигурации.
error-invalid-stored-width = sidebar_width_px должен быть конечным положительным числом или null
error-invalid-window-state = Некорректная сохранённая геометрия окна или слишком много сохранённых окон
error-invalid-worktree-notes = Некорректные сохранённые заметки рабочего дерева
error-linked-file-missing = Файл не найден: { $path }
# $host — компьютер, на который указывает ссылка терминала.
error-link-on-another-host = Эта ссылка указывает на файл на другом компьютере, { $host }. Отсюда он не открывается.
error-local-addresses = Не удалось получить сетевые адреса этой машины: { $error }
error-local-git = Не удалось запустить Git
error-local-network-denied = macOS не разрешила Sheprd доступ к вашей локальной сети. Включите Sheprd в Системные настройки › Конфиденциальность и безопасность › Локальная сеть, затем повторите поиск
error-local-worktree-note = Заметки рабочего дерева остаются в этом приложении и никогда не отправляются демону
error-log-read = Не удалось прочитать журнал { $path }: { $error }
error-malformed-link = Адрес этой ссылки некорректен, поэтому она никуда не ведёт.
error-missing-deletion = Снова откройте диалог удаления.
# HOME — переменная окружения.
error-missing-home = HOME не задан
# XDG_STATE_HOME и HOME — переменные окружения.
error-missing-state-root = не заданы ни XDG_STATE_HOME, ни HOME
error-no-snapshot = Нет текущего снимка демона.
error-no-tab = Вкладка не выбрана.
error-not-a-git-repository = { $path } не находится в репозитории Git
error-not-connected = Нет подключения к демону.
error-not-in-checkout = Текущий каталог не находится в рабочей копии Git.
error-orchestrator-items = Не удалось прочитать базу данных оркестратора: { $error }
error-page-stack = В окне нет представления, под которое можно поместить страницу
error-pane-image-decode = Не удалось декодировать изображение, размещённое панелью.
error-pane-image-limit = Изображение, размещённое панелью, превышает лимит декодированного размера.
# Ошибка файла или папки.
error-path = { $path }: { $error }
error-popup-opener = Страница, открывшая всплывающее окно, больше не находится в окне
error-preferences-path = у пути к настройкам нет родительского каталога
# XDG_CONFIG_HOME — переменная окружения.
error-relative-config-root = XDG_CONFIG_HOME должен быть абсолютным путём
error-remote-agent-tools = Не удалось установить инструменты агента на SSH-хосте: { $error }
# $method — запрос демона, который завершился ошибкой, например workspace.create.
error-request = { $method }: { $error }
error-screenshot-image = Не удалось преобразовать изображение страницы в PNG
error-screenshot-write = Не удалось записать снимок экрана в { $path }: { $error }
error-selection-offscreen = Выделение охватывает строки, которые панель больше не показывает.
error-selection-size = Выделение слишком большое для копирования.
error-selection-stale = Выбранная панель больше не отображается на экране.
error-settings-save = Не удалось завершить сохранение настроек: { $error }
error-skill-install = Не удалось установить навык агента в { $path }: { $error }
error-ssh-config = Не удалось прочитать { $path }: { $error }
error-stale-close-target = Исходная цель изменилась или больше не существует. Отмените и попробуйте снова.
error-stale-connection = Выбранное соединение изменилось или не готово. Отмените и попробуйте снова.
error-stale-pane = Исходная панель изменилась или больше не существует. Отмените и попробуйте снова.
error-stale-tab = Исходная вкладка изменилась или больше не существует. Отмените и попробуйте снова.
error-stale-workspace = Рабочее пространство больше недоступно. Закройте и снова откройте меню.
error-state-file-size = { $path } превышает { $limit } байт
error-unsupported-command = Это действие команды не поддерживается этим клиентом.
error-web-view = Не удалось создать страницу: { $error }
error-window-handle = Не удалось получить доступ к нативному окну для страницы: { $error }
error-workspace-checkout-changed = Рабочая копия изменилась. Закройте и снова откройте меню.
error-workspace-group-changed = Группа рабочих пространств изменилась. Закройте и проверьте группу ещё раз.
error-workspace-repository-changed = Репозиторий изменился. Закройте и снова откройте меню.
error-worktree-list = Некорректный или слишком большой список рабочих деревьев. Закройте и снова откройте меню.
error-worktree-list-decode = Повреждённый список рабочих деревьев. Закройте и снова откройте меню.
error-worktree-selection = Выберите рабочую копию из списка рабочих деревьев демона.
