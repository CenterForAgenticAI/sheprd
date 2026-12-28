# Окно настроек: рамка, список разделов, поиск и нижняя строка, а также
# заголовок и описание каждой строки, которую может найти поиск (catalog.rs);
# страницы тоже показывают строки по ним. Остальной текст каждой страницы
# находится в своём файле.

settings-title = Настройки
settings-search-placeholder = Поиск настроек
settings-sections-label = Разделы настроек
settings-sections = Разделы
settings-results = Результаты
settings-search-empty = Подходящих настроек нет.
# Результат поиска: страница, на которой он находится, затем заголовок строки.
settings-search-result = { $section } › { $title }
settings-loading = Загрузка параметров...
settings-finishing = Завершение сохранения параметров перед закрытием...
settings-saved = Все изменения сохранены.
settings-saved-cloud = Поля аккаунта сохраняются кнопкой «Сохранить»; вход и удаление применяются сразу.
# $drafts перечисляет несохранённые части — каждая из сообщений settings-draft-.
settings-unsaved = Не сохранено: { $drafts } — будет сохранено при закрытии этого окна
settings-draft-theme = тема
settings-draft-layout = раскладка
settings-draft-sidebar = боковая панель
settings-save-now = Сохранить сейчас
settings-reload = Перезагрузить
settings-error-system-appearance = Не удалось применить системное оформление: { $error }
# К какому приложению относится настройка — метка рядом с ней.
settings-source-herdr = Herdr
settings-source-herdr-ui = Sheprd
# Нижняя строка после сохранения: что пошло не так при сохранении или повторном чтении файлов.
settings-saved-unreloaded = Сохранено; не удалось перечитать текущие параметры
settings-save-failed-reloaded = Не удалось сохранить; текущие параметры перечитаны
settings-save-failed = Не удалось сохранить; перечитайте перед повторным редактированием
settings-saved-daemon-unqueued = Сохранено; перезагрузка демона не поставлена в очередь: { $error }
settings-error-save = Не удалось сохранить настройки: { $error }
settings-error-reload = Не удалось перечитать настройки; текущие параметры оставлены без изменений: { $error }
settings-error-load-herdr = Не удалось загрузить настройки Herdr: { $error }

## Общие элементы для элементов управления на страницах.

# Почему строки, редактирующие собственный файл Herdr, отключены.
settings-shared-read-only = Настройки Herdr доступны только для чтения на этой платформе.
settings-shared-unavailable = Настройки Herdr недоступны. Перезагрузите, чтобы попробовать снова.
# Первый пункт выпадающего списка, который может следовать файлу Herdr,
# со значением из Herdr; остальные пункты переопределяют его.
settings-use-herdr = Использовать настройку Herdr · { $value }
settings-on = Вкл.
settings-off = Выкл.
# Где уведомление появляется в окне.
settings-position-top-left = Сверху слева
settings-position-top-center = Сверху по центру
settings-position-top-right = Сверху справа
settings-position-bottom-left = Снизу слева
settings-position-bottom-center = Снизу по центру
settings-position-bottom-right = Снизу справа
# Под числовым полем со стрелками: какие значения оно принимает.
settings-number-range = от { $min } до { $max }
# Единицы после значения числового поля.
settings-unit-percent = %
settings-unit-pixels = px
settings-unit-seconds = с
# Хост без собственного цвета вместо hex-кода цвета.
settings-swatch-none = нет

## Верхние страницы в боковой панели настроек в стиле macOS.

settings-pane-appearance = Оформление
settings-pane-workspace = Рабочее пространство
settings-pane-agents = Агенты и чат
settings-pane-code = Код и инструменты

## Навигация, фильтры поиска, переходы вглубь и живой предпросмотр.

settings-nav-back = Назад
settings-nav-forward = Вперёд
settings-filter-all = Все
settings-filter-modified = Изменённые
settings-filter-clear = Сбросить фильтр
settings-search-open = Открыть
settings-search-results-count = Найдено настроек: { $count }
settings-drill-typography = Типографика
settings-drill-surfaces = Поверхности и оформление
settings-drill-agents-more = Сочетания клавиш
settings-drill-ecosystem = Экосистема
settings-drill-cloud-providers = Облачные провайдеры
settings-badge-on = Вкл. { $count }
settings-badge-live = Активно
settings-badge-off = Выкл.
settings-preview-title = Живой предпросмотр
settings-preview-host = Этот Mac
settings-preview-workspace = Рабочее пространство
settings-preview-worktree = feature-branch
settings-preview-agent = Агент · работает
settings-preview-terminal = Терминал готов

## Страницы и строка под заголовком каждой страницы.

settings-section-general = Общие
settings-section-theme = Тема
settings-section-sidebar = Боковая панель
settings-section-indicators = Индикаторы
settings-section-fonts = Шрифты
settings-section-status-bar = Строка состояния
settings-section-tabs-and-panes = Вкладки и панели
settings-section-chat = Чат
settings-section-code = Код
settings-section-notifications = Уведомления
settings-section-integrations = Интеграции
settings-section-plugins = Плагины
settings-section-providers = Провайдеры
settings-section-cloud-devices = Облачные устройства
settings-section-machines = Виртуальные машины
settings-section-remote-control = Удалённое управление
settings-section-labs = Лаборатория
settings-section-configuration = Конфигурация
settings-lead-general = Язык, прокрутка, буфер обмена, рабочие деревья и обновления.
settings-lead-theme = Наведите на тему, чтобы попробовать её в приложении; нажмите, чтобы сохранить.
settings-lead-sidebar = Изменения сразу применяются ко всем открытым окнам.
settings-lead-indicators = Как статус агента показывается в боковой панели, вкладках и свёрнутой рейке. «Работает» всегда движется; при уменьшенном движении остаётся неподвижным.
settings-lead-fonts = У каждого начертания могут быть свои семейство и размер.
settings-lead-chat = Как выглядят чаты агентов, где они запускаются и как по умолчанию раскрываются их блоки кода. Кнопки в самом блоке кода по-прежнему меняют только этот блок.
settings-lead-status-bar = Какие элементы показывает нижняя панель и насколько компактно.
settings-lead-code = Просматривайте код и diff рядом с терминалами через сервер Visual Studio Code.
settings-lead-integrations = Агенты, которых Herdr может запускать и отслеживать.
settings-lead-plugins = Показывать в боковой панели то, что сообщают ваши плагины.
settings-lead-providers = Войдите в хосты кода и сервисы ревью: GitHub, GitLab, Azure DevOps, Greptile и ваши собственные ревьюеры.
settings-lead-cloud-devices = Включайте облачных провайдеров и настраивайте аккаунты.
settings-lead-machines = Виртуальные машины, работающие внутри вкладок. Каждая продолжает работать при закрытой вкладке, пока вы её не остановите или не приостановите, а при выходе сохраняется или корректно выключается.
settings-lead-remote-control = Позволяет телефону использовать этот компьютер: чаты, терминалы и уведомления — по вашей сети, через Tailscale или реле. Fleet работает на этом.
settings-lead-labs = Экспериментальные и разработческие возможности отдельно от повседневных настроек.
settings-lead-configuration = Файлы, лежащие в основе этих настроек. Сохранённые изменения перезагружаются автоматически.

## Строки в порядке каталога: сначала заголовок, затем описание.

settings-theme-mode = Оформление
settings-theme-mode-description = Выберите тему для светлого и тёмного режима или следуйте системе.
settings-theme-side = Редактируется
settings-theme-side-description = Какую сторону пары меняют темы ниже.
settings-theme-follow = Следовать теме Herdr
settings-theme-follow-description = Использовать тему из собственной конфигурации Herdr вместо выбора в GUI.
settings-theme-contrast = Высокая контрастность
settings-theme-contrast-description = Повысить контрастность текста и маркеров во всех темах.
settings-theme-source = Источник
settings-theme-source-description = Темы Ghostty применяются к этому приложению; темы Herdr — общие.
settings-theme-backdrop = Фон
settings-theme-backdrop-description = Что показывать за главным окном: сплошной цвет, полупрозрачность или изображение.
settings-theme-padding-left = Слева
settings-theme-padding-left-description = Отступ терминала со стороны боковой панели.
settings-theme-padding-right = Справа
settings-theme-padding-right-description = Отступ терминала справа.
settings-theme-padding-top = Сверху
settings-theme-padding-top-description = Отступ терминала над терминалом.
settings-theme-padding-bottom = Снизу
settings-theme-padding-bottom-description = Отступ терминала под терминалом.
settings-sidebar-layout = Пресет раскладки
settings-sidebar-layout-description = Форма и плотность строк; отступы ниже отсчитываются от пресета.
settings-sidebar-select = Отметки выбора
settings-sidebar-select-description = Что подсвечивает выбор рабочего пространства, кроме его собственной строки.
settings-sidebar-device-footer = Нижняя панель устройств
settings-sidebar-device-footer-description = Выбор устройства и его кнопки. «Авто» показывает её при двух и более устройствах.
settings-sidebar-change-counts = Счётчики изменений
settings-sidebar-change-counts-description = Строки +добавлено/-удалено под рабочим деревом: по его pull request или по незакоммиченным изменениям относительно HEAD.
settings-sidebar-show-changes-panel = Показывать панель изменений
settings-sidebar-show-changes-panel-description = Держать список незакоммиченных файлов выбранного проекта рядом с терминалами.
settings-sidebar-show-agents = Показывать агентов
settings-sidebar-show-agents-description = Показывать работающих агентов в боковой панели.
settings-sidebar-agents-placement = Размещение агентов
settings-sidebar-agents-placement-description = Отдельный раздел под рабочими пространствами или под рабочим пространством, в котором работает каждый агент.
settings-sidebar-show-agents-header = Показывать заголовок агентов
settings-sidebar-show-agents-header-description = Строка заголовка «Агенты» с переключателем сортировки.
settings-sidebar-show-search = Показывать поиск
settings-sidebar-show-search-description = Поле поиска над рабочими пространствами.
settings-sidebar-repository-icons = Показывать значки репозиториев
settings-sidebar-repository-icons-description = Аватар владельца репозитория в начале каждой строки рабочего пространства.
settings-sidebar-device-icons = Показывать значки устройств
settings-sidebar-device-icons-description = Метка перед именем каждого устройства: этот компьютер, облачный провайдер или SSH.
settings-sidebar-gpu-load = Показывать GPU и видеопамять
settings-sidebar-gpu-load-description = Занятость GPU и VRAM каждого хоста строкой под его CPU и памятью или индикатором GPU после имени в компактных раскладках. По умолчанию выключено.
settings-sidebar-disk-space = Показывать место на диске
settings-sidebar-disk-space-description = Использование домашнего тома каждого хоста и свободное место строкой под его нагрузкой или индикатором диска после имени в компактных раскладках. По умолчанию выключено.
settings-sidebar-load = Нагрузка хоста
settings-sidebar-load-description = CPU, память и GPU каждого хоста в боковой панели окна Moonframe: «Компактно» показывает доли рядом с именем (CPU, память, GPU, видеопамять), «Подробно» добавляет строки под ним с графиками и видеопамятью.
settings-sidebar-indent = Отступ
settings-sidebar-indent-description = Пиксели для каждого уровня вложенности.
settings-sidebar-row-padding = Отступ строки
settings-sidebar-row-padding-description = Вертикальный отступ вокруг текста строки. Не влияет на карточные раскладки.
settings-sidebar-row-gap = Промежуток в строке
settings-sidebar-row-gap-description = Расстояние между точкой статуса строки и её подписью.
settings-sidebar-host-gap = Промежуток хоста
settings-sidebar-host-gap-description = Расстояние между частями заголовка хоста.
settings-sidebar-host-colours = Цвета хостов
settings-sidebar-host-colours-description = Подкрашивать заголовок хоста, рабочие пространства, рабочие деревья и агентов.
settings-indicators-edge-rail = Крайняя полоса
settings-indicators-edge-rail-description = Полоса у переднего края каждой строки в состоянии «работает», «заблокирован» или «готово», в зависимости от выбранных значков.
settings-indicators-sets = Значки
settings-indicators-sets-description = Точки, Solid, Outline, Tiles, Wave, Braille или значки статуса Orca. «Работает» всегда движется.
settings-fonts-terminal = Терминал
settings-fonts-sidebar = Боковая панель
settings-fonts-tabs = Вкладки
settings-fonts-ui = Интерфейс
settings-fonts-all-row = Все начертания
settings-status-usage = Использование
settings-status-usage-description = Использование тарифов для подключённых AI-сервисов, подробно или компактно.
settings-status-system-load = CPU и память
settings-status-system-load-description = Скрытие CPU и памяти также убирает их из строк хостов в боковой панели.
settings-status-gpu = GPU и видеопамять
settings-status-gpu-description = Занятость GPU и VRAM выбранного хоста из nvidia-smi, драйвера amdgpu или ioreg на Mac. По умолчанию выключено.
settings-status-disk = Место на диске
settings-status-disk-description = Использование домашнего тома выбранного хоста и свободное место: жёлтый цвет при 80% и красный при 90% заполнения. По умолчанию выключено.
settings-status-network-quality = Задержка и потери сети
settings-status-network-quality-description = Раз в 15 секунд выполняет одно TCP-подключение к 1.1.1.1:443 с этого компьютера — около мегабайта в день.
settings-status-device-tags = Метки устройств
settings-status-device-tags-description = Есть ли у сопряжённых телефонов метки ваших устройств, когда что-то помечено и телефон сопряжён.
settings-status-keep-awake = Не давать уснуть
settings-status-keep-awake-description = Чашка не даёт компьютеру заснуть. System позволяет спать и блокироваться только дисплею, как caffeinate -i. Уже включённая чашка сохраняет свой режим, пока её не выключить и не включить снова.
settings-status-hosts = Устройства
settings-status-hosts-description = Точка для каждого другого устройства и количество подключённых. Нажмите, чтобы увидеть неподключённые.
settings-status-suggestions = Предложения
settings-status-suggestions-description = Лампочка с количеством ожидающих предложений, когда они есть. Нажмите, чтобы открыть список.
settings-status-keep-awake-on-launch = Не давать уснуть при запуске
settings-status-keep-awake-on-launch-description = Автоматически включать чашку «Не давать уснуть» при каждом открытии Sheprd.
settings-status-theme = Тема
settings-status-shortcuts = Сочетания клавиш
settings-status-report-issue = Сообщить о проблеме
settings-status-overflow = Когда элементы не помещаются
settings-status-overflow-description = «Полка» убирает наименее важные элементы, сначала «Сообщить о проблеме», за кнопку «+N», которая показывает их по группам. «Сжимать» оставляет все элементы, сокращая подписи и обрезая остальное.
settings-general-language = Язык
settings-general-language-description = Язык интерфейса Sheprd. «Системный» следует порядку предпочитаемых языков системы. Текст без перевода показывается на английском.
settings-general-ports = Показывать прослушиваемые порты
settings-general-ports-description = Чипы портов на рабочих пространствах с dev-сервером.
settings-general-checkpoints = Контрольные точки ходов агента
settings-general-checkpoints-description = Делать снимок рабочего дерева после каждого хода агента.
settings-general-smooth-scroll = Плавная прокрутка
settings-general-smooth-scroll-description = Прокручивать историю терминала между строками; когда выключено — прыжками по целым строкам.
settings-general-copy-on-select = Копировать при выделении
settings-general-copy-on-select-description = Выкл.: ⌘C / Ctrl-C копирует выделенный фрагмент.
settings-general-copied-toast = Уведомление о копировании
settings-general-clipboard-position = Положение уведомления
settings-general-merged-worktrees = Удалять рабочие деревья слитых PR
settings-general-merged-worktrees-description = Удаляет чистое связанное рабочее дерево и закрывает его рабочее пространство, когда его PR слит. Для рабочего пространства в фокусе сначала спрашивает.
settings-general-auto-pull = Автоматически подтягивать удалённые изменения Git
settings-general-auto-pull-description = Получает изменения с remote и делает fast-forward для основной ветки и всех остальных веток с upstream, когда они чистые и неактивны. Применяет коммиты, отправленные кем угодно с правом записи в эти remote, без запроса.
settings-general-section-auto-moves = Автоматические перемещения
settings-general-auto-moves = Разрешить автоматические перемещения
settings-general-auto-moves-description = Позволяет агенту попросить о переносе своего worktree на менее загруженное устройство через Teleport. Sheprd спросит вас один раз для каждого устройства. Команды этого не меняют.
settings-general-auto-move-hosts = Устройства, куда можно переносить worktree
settings-general-auto-move-hosts-description = На включённое устройство любой агент сможет без запроса перенести свой worktree вместе с небольшими игнорируемыми файлами, например .env. Чтобы работа могла вернуться на этот компьютер, включите и его.
# Под устройством, которое пользователь ещё не разрешил и не запретил.
settings-general-auto-move-asks = В первый раз Sheprd спросит
# $id is a device's ID, for one the settings still name.
settings-general-auto-move-gone = { $id } (больше не сохранено)
settings-general-browser-skill = Обучать локальных агентов использованию вкладок браузера
settings-general-browser-skill-description = Устанавливается в ~/.claude и ~/.agents, поддерживается в актуальном состоянии.
settings-general-launch-at-login = Запускать при входе в систему
settings-general-launch-at-login-description = Открывать Sheprd при входе в систему.
settings-general-auto-update = Автоматически устанавливать обновления
settings-general-auto-update-description = Загружает, устанавливает и перезапускает Sheprd, когда доступен новый релиз. Терминалы и агенты продолжают работать.

settings-general-xwayland = Вкладки браузера на Wayland
settings-general-xwayland-description = После перезапуска все окна Sheprd используют XWayland. Другие приложения на том же X11-дисплее могут видеть содержимое окон и перехватывать нажатия клавиш, включая пароли в терминале.
settings-general-auto-update-clis = Автоматически обновлять CLI агентов
settings-general-auto-update-clis-description = Держит установленные CLI агентов (Claude, Codex, Antigravity, OpenCode, Pi и другие) обновлёнными в фоне, чтобы новые модели появлялись сразу.
settings-general-update-beta = Устанавливать бета-версии
settings-general-update-beta-description = Бета-версии выходят до повышения до стабильных. Выключение этого параметра никогда не откатывает версию назад; установки через Homebrew обновляются на месте, пока он включён.
settings-tabs-layout = Раскладка вкладок
settings-tabs-layout-description = Как полосы вкладок рисуют вкладки. Также в меню «Вид > Раскладка вкладок».
settings-tabs-agent-title = Показывать заголовки агентов на вкладках
settings-tabs-agent-title-description = Вкладка без собственного имени показывает заголовок терминала своего агента вместо номера.
settings-tabs-backend-label = Показывать бэкенд в углу вкладки
settings-tabs-backend-label-description = Рисует бэкенд терминала панели в фокусе поверх правого нижнего угла её вкладки. Правый клик по вкладке показывает это в любом случае.
settings-tabs-position = Положение
settings-tabs-hide-single = Скрывать при одной вкладке
settings-tabs-confirm-tab = Подтверждать перед закрытием вкладки
settings-tabs-confirm-pane = Подтверждать перед закрытием панели
settings-tabs-confirm-workspace = Подтверждать перед закрытием рабочего пространства
settings-tabs-undo-close = Отменять закрытие вкладки
settings-tabs-undo-close-description = Закрытая вкладка терминала продолжает работать скрыто 10 секунд или столько, сколько указано в `seconds` в [undo_close_tab]. «Открыть закрытую вкладку» возвращает ту же вкладку с всё ещё работающими программами. Другие клиенты демона видят её до этого момента.
settings-tabs-focus-follows-mouse = Фокус следует за мышью
settings-tabs-focus-follows-mouse-description = Указатель выбирает активную панель внутри разделённой вкладки терминала.
settings-tabs-herdr-2-scrollback = Буфер прокрутки терминала
settings-tabs-herdr-2-scrollback-description = Сколько строк вывода хранит каждый терминал Herdr 2 или tmux для прокрутки назад. Терминалы, открытые после этого, будут использовать новый размер.
# $lines — количество строк вывода терминала.
settings-tabs-herdr-2-scrollback-lines = { $lines }
settings-tabs-pane-history = Восстанавливать scrollback Herdr 1 после перезапуска
settings-tabs-pane-history-description = Экспериментально. Herdr 1 сохраняет вывод панели в session-history.json и воспроизводит его при перезапуске демона. Herdr 2 не требует настройки: herdr-core держит терминалы запущенными, поэтому они возвращаются с выводом в пределах буфера прокрутки выше.
settings-chat-layout = Раскладка чата
settings-chat-layout-description = Как представления чата рисуют сообщения и поле ввода: на временной шкале, пузырями как в приложении Claude, экраном терминала Claude Code, как документ, одной карточкой на ход, пузырями как в Messages или в одном спокойном столбце как в iA Writer. Кнопка в заголовке чата тоже переключает их по кругу.
settings-chat-rail = Правая панель чата
settings-chat-rail-description = Что рисует правую панель рядом с чатом: встроенный Luau-рейл сессии (с полосой прогресса TODO, цветными значками статуса и разделителями), классический нативный рейл или пользовательский Luau-мод, объявляющий places = ["chat_rail"] в вашей папке gpui-mods.
settings-chat-full-width = Чат на всю ширину
settings-chat-full-width-description = Использовать всё доступное пространство для сообщений и поля ввода.
settings-chat-width = Ширина чата
settings-chat-width-description = Максимальная ширина чтения в логических пикселях. Узкие окна подстраиваются автоматически.
settings-chat-agents = Предлагаемые агенты
settings-chat-agents-description = Какие установленные агенты предлагают лаунчеры чатов, меню агентов в поле ввода и диалог нового рабочего дерева на каждом хосте, вместе с моделями и режимами, которые там нашёл sheprd-acp. Выключите те, которые не используете; хотя бы один остаётся включённым. Чат, запущенный по имени, например через sheprd chat new, всё равно запустится.
settings-chat-agents-host = Хост
settings-chat-agents-local = Этот компьютер
settings-chat-agents-refresh = Обновить
settings-chat-agents-refreshing = Проверка…
settings-chat-agents-loading = Проверка установленных агентов на {$host}…
settings-chat-agents-unprobed = На {$host} ещё не проверялось. Нажмите «Обновить», чтобы запросить sheprd-acp там.
settings-chat-agents-empty = На {$host} не найдено поддерживаемых агентов чата.
settings-chat-agent-models = Модель: {$active} · доступно: {$count} ({$models})
settings-chat-agent-model-single = Модель: {$model}
settings-chat-agent-models-more = +ещё {$count}
settings-chat-agent-thinking = Размышление: {$level}
settings-chat-agent-modes = Режимы: {$modes}
settings-chat-agent-installed-unopened = Установлен на этом хосте — откройте здесь чат, чтобы загрузить его модели и режимы.
settings-chat-agents-missing-section = Установить недостающих агентов
settings-chat-agent-not-installed = Не установлен на {$host}.
settings-chat-agent-cannot-install = Этого агента нельзя установить автоматически.
settings-chat-agent-install = Установить
settings-chat-agent-installing = Установка…
settings-chat-agent-retry = Повторить
settings-chat-agent-sign-in = Войти
settings-chat-agent-auth-title = Вход в {$agent} на {$host}
settings-chat-agent-auth-choose = Выберите способ входа, чтобы авторизовать {$agent} на {$host}.
settings-chat-agent-auth-api-key-instructions = Вставьте API-ключ для {$agent}. Он будет сохранён приватно в ~/.config/sheprd/agent-env/{$id}.env.
settings-chat-agent-auth-api-key-label = API-ключ
settings-chat-agent-auth-starting = Запуск {$method}…
settings-chat-agent-auth-code-label = Код авторизации
settings-chat-agent-auth-no-command = Для {$agent} нет доступной команды входа без интерактива.
settings-chat-agent-auth-invalid-code = Введите корректный код или API-ключ.
settings-chat-agent-auth-open-link = Открыть страницу входа
settings-chat-agent-auth-copy-code = Скопировать код ({$code})
settings-chat-agent-auth-code-placeholder = Вставьте код или API-ключ…
settings-chat-agent-auth-submit = Отправить
settings-chat-agent-auth-close = Закрыть
settings-chat-agent-auth-saved = Сохранено {$var} для {$agent} на {$host}.
settings-chat-agent-auth-done = Выполнен вход в {$agent} на {$host}.
settings-chat-agent-auth-waiting = Ожидание ссылки для входа…
settings-chat-launcher = Запуск чата
settings-chat-launcher-description = Где полосы вкладок предлагают чат в один клик с каждым установленным агентом. «+» по-прежнему открывает вкладку терминала в любом месте.
settings-chat-pi-program = Программа Pi
settings-chat-pi-program-description = Какую программу семейства pi запускают чаты агентов: сам pi, Pi-Bolt или pig. Если одна не установлена, чат переключится на другую программу.
settings-chat-pi-program-off = Сначала включите агента Pi выше.
settings-chat-usage-suggestions = Выбирать агентов по лимитам плана
settings-chat-usage-suggestions-description = Когда агент приближается к лимиту, предлагать переключение в поле ввода и запускать новые чаты с другим доступным агентом.
settings-chat-auto-convert = Открывать новых агентов как чаты
settings-chat-auto-convert-description = Перемещать каждого агента Claude, Codex, Copilot или OpenCode, запущенного в терминале вами или другим инструментом, в чат, когда он несколько секунд простаивает. Уже работающие агенты, те, в которые вы печатаете, и чаты, возвращённые обратно, остаются в своих терминалах.
settings-chat-auto-rename-spaces = Автоматически переименовывать пространства
settings-chat-auto-rename-spaces-description = Переименовывать безымянное пространство или пространство, названное по первому промпту, в фоне после хода агента, когда достаточно контекста (при необходимости подождав до 3 раундов), не отправляя ничего в ваш чат. Настройте промпт в ~/.config/sheprd/chat-prompts/space-name.md.
settings-chat-message-effects = Эффекты сообщений
settings-chat-message-effects-description = Воспроизводить эффекты пузырей и экрана в ответах агента. Выключите, чтобы показывать невидимые чернила как обычный текст и скрыть ссылки для повтора.
settings-chat-wizz-shake = Тряска Wizz
settings-chat-wizz-shake-description = Насколько сильно трясётся чат, когда ответ агента просит вашего внимания через ::wizz. При 0 чат остаётся на месте и лишь ненадолго затемняется.
settings-chat-agent-modals = Постоянные модальные окна
settings-chat-agent-modals-description = Позволять агентам показывать постоянные модальные окна, runbook'и, мини-diff'ы, запросы секретов и подсветки поверх этого окна Sheprd, пока их не закроют или не разрешат.
settings-chat-global-modals = Глобальные уведомления поверх всех окон
settings-chat-global-modals-description = Позволять срочным блокерам агента (например, касанию YubiKey или запросам 2FA) всплывать поверх всех приложений и пространств, не перехватывая фокус клавиатуры.
settings-chat-progress-pill = Плавающая пилюля прогресса
settings-chat-progress-pill-description = Показывать плавающую мини-пилюлю прогресса поверх всех окон во время долгих запусков агента, которая превращается в срочное уведомление при блокировке.
settings-chat-glide = Плавная прокрутка чата
settings-chat-glide-description = Плавно прокручивать к новому тексту ответа по мере его появления. Когда выключено, чат прыгает к нему по мере прихода каждого фрагмента.
settings-chat-wrap-code = Переносить код
settings-chat-wrap-code-description = Блоки кода переносят длинные строки вместо горизонтальной прокрутки. Кнопка «Перенос» в самом блоке по-прежнему меняет только этот блок.
settings-chat-code-line-numbers = Нумеровать строки кода
settings-chat-code-line-numbers-description = Блоки кода показывают номер каждой строки рядом с ней, чтобы перенесённая строка читалась как одна строка.
settings-chat-code-stripes = Чередовать цвета строк кода
settings-chat-code-stripes-description = Каждая вторая строка блока кода получает слегка другой фон, чтобы перенесённая строка читалась как одна строка.
settings-chat-link-previews = Предпросмотр ссылок
settings-chat-link-previews-description = «Отправленное здесь» показывает картинку, которую сайт отдаёт для ссылок на него. Запрос такой картинки сообщает сайту адрес этого компьютера; запрашиваются только публичные сайты, никогда этот компьютер и его сеть.
settings-chat-component-look = Представления агента
settings-chat-component-look-description = Как выглядят таблицы, диаграммы и формы, которые агент показывает в чате. «Авто» позволяет агенту выбирать для каждого случая; любой другой вариант рисует их все одинаково.
settings-chat-device-view = Экран устройства
settings-chat-device-view-button = Кнопка
settings-chat-device-view-auto = Авто
settings-chat-device-view-description = Когда чат использует инструменты Android (например, adb), показывать кнопку или автоматически открывать живой экран. «Выкл.» отключает определение. Вы всегда можете использовать sheprd display open.
settings-chat-render-html = HTML-блоки
settings-chat-long-paste = Прикреплять длинные вставки как файлы
settings-chat-long-paste-description = Вставка в поле ввода, достигающая любого из лимитов ниже, сохраняется как файл .txt и прикрепляется, чтобы агент получил её как файл, а не как часть вашего сообщения. Когда выключено, каждая вставка вставляется как текст.
settings-chat-long-paste-chars = Лимит символов вставки
settings-chat-long-paste-chars-description = Вставка длиной не меньше этого числа символов прикрепляется как файл.
settings-chat-long-paste-lines = Лимит строк вставки
settings-chat-long-paste-lines-description = Вставка длиной не меньше этого числа строк прикрепляется как файл.
settings-chat-long-message = Показывать длинные сообщения как файлы
settings-chat-long-message-description = Отправленное вами сообщение, достигающее любого из лимитов ниже, показывается в чате как кнопка Message.txt, открывающая его. Агент в любом случае получает полный текст. Когда выключено, каждое сообщение показывается как текст.
settings-chat-long-message-chars = Лимит символов сообщения
settings-chat-long-message-chars-description = Сообщение длиной не меньше этого числа символов показывается как файл.
settings-chat-long-message-lines = Лимит строк сообщения
settings-chat-long-message-lines-description = Сообщение длиной не меньше этого числа строк показывается как файл.
settings-chat-render-html-description = Как по умолчанию открывается HTML-блок агента: «Всегда» загружает живую страницу в сообщении, «По клику» показывает карточку, которая загружает страницу по нажатию, а «Никогда» показывает его код. Кнопка в самом блоке всё равно переключает между страницей и кодом.
settings-code-mode = Сервер VS Code
settings-code-mode-description = Запускать VS Code автоматически или использовать адрес сервера, который запускаете вы.
settings-notif-delivery = Доставлять уведомления агента
settings-notif-delivery-description = Sheprd показывает их в приложении, а «Системные» отправляет уведомления ОС; нажатие на такое уведомление открывает соответствующего агента. Собственная настройка уведомлений Herdr не меняется.
settings-notif-when-closed = Когда Sheprd закрыт
settings-notif-when-closed-description = Продолжать отправлять системные уведомления об агентах этого компьютера, пока Sheprd закрыт, из небольшого фонового сервиса. Нажатие на уведомление открывает Sheprd на этом агенте.
# Что последний раз сообщил фоновый сервис — после описания строки.
settings-notif-when-closed-running = Он работает.
settings-notif-when-closed-stopped = Он ещё не запущен; Sheprd настроит его при запуске.
settings-notif-when-closed-missing = В этой сборке Sheprd его нет.
# $error — что система сообщила при последней неудачной отправке уведомления.
settings-notif-when-closed-failed = Последнее уведомление не удалось отправить: { $error }
settings-notif-finished = Уведомления о завершении
settings-notif-finished-description = Выкл. убирает уведомление в конце каждого хода агента; «нужно внимание» всё равно показывается.
settings-notif-quiet-hours = Тихие часы
settings-notif-quiet-hours-description = Ежедневный период по времени этого компьютера, когда звуки, всплывающие и системные уведомления остаются тихими. Значок и обзор всё равно обновляются, а «Недавние уведомления» сохраняет то, что было отложено.
settings-notif-delay = Задержка
settings-notif-delay-description = Подождать перед показом уведомления, чтобы короткие ходы оставались тихими.
settings-notif-position = Положение
settings-notif-sound = Общие звуки агента
settings-notif-sound-description = Выключение заглушает уведомления агентов и в Herdr, и в Sheprd.
settings-notif-volume = Громкость
settings-notif-volume-description = Установите ноль, чтобы заглушить и предпрослушивание.
settings-integrations-search = Интеграции
settings-integrations-search-description = Агенты, которых Herdr может запускать и отслеживать.
settings-plugins-values = Значения в боковой панели
settings-plugins-values-description = Показывать значение, которое сообщает плагин, отдельной строкой в боковой панели.
settings-cloud-accounts = Облачные аккаунты
settings-cloud-accounts-description = Аккаунты для каждого облачного провайдера и машины, сохранённые как устройства.
settings-cloud-setup = Настройка нового устройства
settings-cloud-setup-description = Агенты, такие как Claude Code, Codex, Gemini CLI или OpenCode, и скрипт настройки, устанавливаемые при первом подключении нового облачного устройства.
settings-remote-enabled = Удалённое управление
settings-remote-enabled-description = Раздаёт ваши чаты сопряжённым телефонам по HTTPS как пользовательский сервис.
settings-remote-keep-running = Продолжать работать после выхода из Sheprd
settings-remote-keep-running-description = Телефоны продолжают работать, а уведомления приходят и после закрытия приложения.
settings-remote-port = Порт
settings-remote-port-description = HTTPS-порт, к которому подключаются телефоны.
settings-remote-bind = Слушать на
settings-remote-bind-description = Все интерфейсы или только адрес одной сети.
settings-remote-addresses = Адреса
settings-remote-addresses-description = Адреса, по которым телефоны могут подключиться к этому компьютеру: локальная сеть и Tailscale, когда он работает.
settings-remote-certificate = Сертификат
settings-remote-certificate-description = Собственный центр сертификации демона и его отпечаток или ваши собственные файлы.
settings-remote-notifications = Текст уведомлений
settings-remote-notifications-description = Включать ли в уведомления на телефоне короткий фрагмент сообщения.
settings-remote-idle = Забывать неактивные устройства через
settings-remote-idle-description = День, неделю, месяц или никогда: как долго сопряжённое устройство может отсутствовать.
settings-remote-pair-card = Сопрячь устройство
settings-remote-pair-card-description = Показать QR-код для сканирования телефоном или для обнаружения компьютером поблизости, а затем подтвердить.
settings-remote-mobile-apps = Sheprd на вашем телефоне
settings-remote-mobile-apps-description = Установите его на телефон перед сопряжением: из TestFlight на iPhone и iPad или из бета-версии в Google Play на Android. На самом телефоне откройте sheprd.org/testflight или sheprd.org/android.
settings-remote-mobile-apps-ios = Приложение для iPhone
settings-remote-mobile-apps-ios-note = Бета в TestFlight, также для iPad
settings-remote-mobile-apps-android = Приложение для Android
settings-remote-mobile-apps-android-note = Бета в Google Play
settings-remote-devices = Сопряжённые устройства
settings-remote-devices-description = Устройства, которые могут управлять вашими чатами, и время, когда каждое из них было видно последний раз. Отозвать можно здесь.
settings-config-local = Настройки Sheprd
settings-config-local-description = Файл с собственными настройками Sheprd на этой машине.
settings-config-shared = Конфигурация Herdr
settings-config-shared-description = Файл конфигурации Herdr, который также читает его терминальный клиент.
settings-config-reload = Перезагрузить конфигурацию
settings-config-reload-description = Перечитывает оба файла. Демон не перезапускается.
settings-configuration-section-daemons = Демоны
settings-config-daemon-remote = Демон удалённого управления
settings-config-daemon-remote-description = Раздаёт чаты и синхронизацию Fleet сопряжённым телефонам и компьютерам. Телефоны переподключаются сами.
settings-config-daemon-core = Ядро терминала (herdr-core)
settings-config-daemon-core-description = Перезапускает herdr-core из двоичного файла рядом с Sheprd. Запущенные терминалы продолжают работать.
settings-config-daemon-core-restarting = Перезапуск herdr-core…
settings-config-daemon-core-failed = Не удалось перезапустить herdr-core: { $error }
settings-config-daemon-restart = Перезапустить

settings-agent-guide-dismiss = Скрыть подсказки для агента

settings-tabs-terminal-backend = Бэкенд терминала
settings-tabs-backend-herdr = Herdr 1
settings-tabs-backend-core = Herdr 2
settings-tabs-backend-tmux = tmux

settings-section-voice = Голос

settings-section-sound = Звук
settings-status-keep-awake-dim = Затемнять при бездействии
settings-status-keep-awake-dim-description = Пока чашка не даёт экрану погаснуть, каждый экран затемняется через это время без ввода. Касание клавиатуры, мыши или тачпада возвращает яркость. Воспроизводимое видео не затемняется.
settings-unit-megabytes = МБ
settings-section-mcp = MCP
settings-lead-mcp = Подключите инструменты один раз и используйте их во всех агентах. Делитесь только серверами, которым доверяете.
settings-mcp-installed = Установленные серверы
settings-mcp-add = Добавить сервер
settings-mcp-edit = Изменить
settings-mcp-save = Сохранить
settings-mcp-enable = Включить
settings-mcp-disable = Отключить
settings-mcp-approve = Разрешить на этом компьютере
settings-mcp-remove = Удалить
settings-mcp-confirm = Подтвердить удаление
settings-mcp-cancel = Отмена
settings-mcp-in = Войти
settings-mcp-move = Перенести вход сюда
settings-mcp-out = Выйти
settings-mcp-share = Поделиться с парком
settings-mcp-sync = Синхронизировать общие серверы с парком
settings-mcp-refresh = Обновить
settings-mcp-import = Импортировать из Claude или Codex
settings-mcp-copy = Скопировать настройку для терминального агента
settings-mcp-copied = Настройка скопирована в буфер обмена.
settings-mcp-name = Имя
settings-mcp-agents = Разрешённые агенты
settings-mcp-tools = Разрешённые инструменты
settings-mcp-workspace = Запускать в папке чата
settings-mcp-loading = Чтение серверов и входов…
settings-mcp-saving = Сохранение настроек…
settings-mcp-authorizing = Поиск способов входа…
settings-mcp-browser = Завершите вход в браузере.
settings-mcp-needed = Требуется вход
settings-mcp-waiting = Ожидание домашнего компьютера
settings-mcp-untrusted = Проверьте настройки сервера, чтобы разрешить его на этом компьютере.
settings-mcp-ready = Включено
settings-mcp-off = Отключено
settings-mcp-empty = Добавьте сервер ниже, чтобы его инструменты были доступны новым чатам.
settings-mcp-review = Проверьте этот запрос перед изменением настроек.
settings-mcp-recommended = Рекомендуемые
settings-mcp-sync-note = Общие серверы видны компьютерам парка. Каждый компьютер одобряет подключение локально. Участники могут запрашивать только короткоживущие OAuth-токены.
settings-mcp-bearer = Bearer-токен
settings-mcp-header-auth = API-ключи
settings-mcp-no-auth = Нет
settings-mcp-probe = Проверить подключение
settings-mcp-testing = Подключение и получение списка инструментов…
settings-mcp-tool-count = { $count ->
    [one] { $count } инструмент
    [few] { $count } инструмента
    [many] { $count } инструментов
   *[other] { $count } инструментов
}
settings-mcp-read-tools = { $count ->
    [one] { $count } инструмент чтения
    [few] { $count } инструмента чтения
    [many] { $count } инструментов чтения
   *[other] { $count } инструментов чтения
}
settings-mcp-write-tools = { $count ->
    [one] { $count } инструмент записи
    [few] { $count } инструмента записи
    [many] { $count } инструментов записи
   *[other] { $count } инструментов записи
}
settings-mcp-tools-note = Названия, описания и права на чтение или запись поступают от сервера. Sheprd их не проверяет.
settings-mcp-tools-limited = Показаны только разрешённые вами инструменты.
settings-mcp-tools-none = Этот сервер не перечисляет ни одного разрешённого вами инструмента.
settings-mcp-tool-undescribed = Без описания.
settings-mcp-live = Подключено
settings-mcp-no-import = Совместимые серверы не найдены.
settings-mcp-sync-pending = Ожидание фонового сервиса парка. Обновите после его подключения.
settings-mcp-search = Поиск рекомендуемых и импортированных серверов
settings-mcp-connected = Подключено · { $count ->
    [one] { $count } инструмент
    [few] { $count } инструмента
    [many] { $count } инструментов
   *[other] { $count } инструментов
}
settings-mcp-hosts = Недавно подключено на { $hosts }
settings-mcp-phone-review = Запрос с сопряжённого телефона. Проверьте цель, аргументы и разрешения перед применением. Команды выполняются от вашего имени. Пустые списки агентов и инструментов разрешают всё.
settings-mcp-phone-add = Добавить и включить эти серверы на этом компьютере. Проверьте каждую команду и её аргументы.
settings-mcp-phone-sync = Возобновить отправку и приём общих определений серверов. Каждый компьютер сам управляет своими одобрениями.
settings-mcp-phone-pause = Приостановить синхронизацию парка на этом компьютере. У других компьютеров копии останутся.
settings-mcp-phone-approve = Доверять этой цели на этом компьютере. После включения она сможет запускаться без повторного запроса.
settings-mcp-phone-share = Поделиться определением и несекретными аргументами с компьютерами парка. Они смогут запрашивать временный OAuth-доступ.
settings-mcp-phone-login = Открыть браузер здесь. Вход в общий сервер делает этот компьютер домашним для его входа.
settings-mcp-phone-access = Применить предложенные правила доступа. Фильтры агентов и инструментов синхронизируются для общих серверов. Выбор папок и процессов остаётся здесь.
settings-mcp-local-folders = Только выбранные папки
settings-mcp-separate-sessions = Отдельные сессии для каждого агента
settings-mcp-decline = Отклонить запрос
settings-mcp-accept = Применить проверенный запрос
settings-mcp-url = URL сервера
settings-mcp-url-note = HTTPS или HTTP для сервера в вашей локальной сети.
settings-mcp-http-warning = Не зашифровано: другие в сети могут читать передаваемые данные, включая ваш вход, а в другой сети на этот адрес может ответить другое устройство. По возможности используйте HTTPS.
settings-mcp-command = Команда
settings-mcp-command-note = Полная команда с аргументами. Заключите аргумент с пробелами в кавычки. Она выполняется с правами вашей учётной записи.
settings-mcp-all-note = Разделяйте имена запятыми. Оставьте пустым, чтобы разрешить все.
settings-mcp-token = Токен
settings-mcp-token-note = Хранится в хранилище учётных данных этого компьютера.
settings-mcp-token-kept = Токен сохранён. Оставьте пустым, чтобы сохранить его.
settings-mcp-client = Client ID
settings-mcp-client-note = Только если вы сами зарегистрировали приложение у провайдера. Оставьте пустым, и Sheprd зарегистрируется сам.
settings-mcp-auth = Аутентификация
settings-mcp-oauth-note = Для входа откроется браузер.
settings-mcp-remote = Удалённый URL
settings-mcp-local = Локальная команда
settings-mcp-variables = Секретные переменные окружения
settings-mcp-variables-note = Их получает только эта команда. Нужна команда с абсолютным путём. Оставьте все значения пустыми, чтобы сохранить прежние.
settings-mcp-variable-add = Добавить переменную
settings-mcp-variable-name = Имя переменной
settings-mcp-variable-value = Значение переменной
settings-mcp-workspace-note = Для серверов, работающих с проектом. Остальные запускаются в домашней папке.
settings-mcp-advanced = Больше параметров
settings-mcp-advanced-hide = Меньше параметров
settings-mcp-new = Добавить сервер…
settings-mcp-pick = Добавить
settings-mcp-added = Добавлено
settings-mcp-add-sign-in = Добавить и войти
settings-mcp-add-connect = Добавить и подключить
settings-mcp-in-again = Войти снова
settings-mcp-review-server = Проверить
settings-mcp-request = Запросить проверку
settings-mcp-fleet = Парк
settings-mcp-tools-unknown = Проверьте подключение, чтобы получить список инструментов этого сервера.
settings-mcp-need-url = Введите URL сервера.
settings-mcp-bad-url = Введите полный URL без имени пользователя. Обычный http:// работает только для серверов в вашей локальной сети.
settings-mcp-need-command = Введите команду.
settings-mcp-bad-quotes = Закройте кавычку в команде.
settings-mcp-bad-header = Дайте каждому заголовку своё имя. Имена, которые задают сами HTTP или MCP (например, Host или Content-Type), использовать нельзя.
settings-mcp-bad-variable = Дайте каждой переменной своё имя из букв, цифр и подчёркиваний.
settings-mcp-bad-name = Используйте в имени буквы, цифры, дефисы и одиночные подчёркивания.
settings-mcp-name-taken = Сервер с именем { $name } уже существует. Выберите другое имя.
settings-mcp-need-token = Введите токен.
settings-mcp-need-values = Введите значение для каждой переменной.
settings-mcp-client-credentials = Учётные данные клиента
settings-mcp-client-credentials-note = Приложение входит от собственного имени. Браузер не открывается.
settings-mcp-client-secret = Секрет клиента
settings-mcp-client-secret-optional = Только если провайдер выдал его вам. Хранится в хранилище учётных данных этого компьютера.
settings-mcp-client-secret-kept = Секрет клиента сохранён. Оставьте пустым, чтобы сохранить его.
settings-mcp-client-secret-missing = На этом компьютере ещё нет секрета клиента.
settings-mcp-client-secret-remove = Удалить секрет клиента
settings-mcp-client-secret-enter = Введите секрет клиента
settings-mcp-needs-client-secret = Требуется секрет клиента
settings-mcp-needs-access = Требуется больше прав: войдите снова
settings-mcp-client-auth = Передавать секрет клиента в
settings-mcp-client-basic = Заголовке Authorization
settings-mcp-client-post = Теле запроса
settings-mcp-scope = Области доступа (scopes)
settings-mcp-scope-note = Необязательно. Разделите пробелами. Оставьте пустым, чтобы запросить то, что просит сервер.
settings-mcp-authorize-url = URL авторизации
settings-mcp-endpoints-note = Необязательно. Введите оба URL (авторизации и токена) или не вводите ни один, чтобы Sheprd нашёл их сам.
settings-mcp-token-url = URL токена
settings-mcp-token-url-note = Необязательно. Оставьте пустым, чтобы Sheprd нашёл его сам.
settings-mcp-callback-url = Callback URL
settings-mcp-callback-url-note = Необязательно. Для провайдера, которому нужен другой порт или путь: http://127.0.0.1:PORT/PATH или http://localhost:PORT/PATH.
settings-mcp-callback-register = Зарегистрируйте этот адрес обратного вызова у провайдера:
settings-mcp-callback-copy = Копировать
settings-mcp-callback-copied = Скопировано
settings-mcp-callback-port = Выбрать свободный порт
settings-mcp-no-free-port = Свободный порт не найден. Введите Callback URL с другим портом.
settings-mcp-keys-note = Передаются с каждым запросом. Значения хранятся в хранилище учётных данных этого компьютера.
settings-mcp-keys-kept = Значения сохранены. Оставьте все значения пустыми, чтобы сохранить их, или заполните все, чтобы изменить любое.
settings-mcp-key-header = Заголовок
settings-mcp-key-param = Параметр URL
settings-mcp-key-name = Имя
settings-mcp-key-value = Значение
settings-mcp-key-add = Добавить ключ
settings-mcp-headers = Секретные заголовки
settings-mcp-params = Секретные параметры URL
settings-mcp-url-secret = URL содержит секрет ({ $names }). URL отображаются и могут передаваться в ваш парк, поэтому его нельзя сохранять там.
settings-mcp-url-secret-move = Перенести в API-ключи
settings-mcp-secret-in-url = Сначала уберите секрет из URL.
settings-mcp-need-client = Введите Client ID.
settings-mcp-need-client-secret = Введите секрет клиента.
settings-mcp-need-endpoints = Введите оба URL (авторизации и токена) или оставьте оба пустыми.
settings-mcp-bad-endpoint = Введите полный HTTPS URL для URL авторизации и URL токена.
settings-mcp-bad-callback = Введите адрес обратного вызова, например http://127.0.0.1:17823/callback, с портом и без параметров запроса.
settings-mcp-bad-param = Дайте каждому параметру URL своё имя длиной до 64 символов без пробелов.
settings-mcp-param-in-url = В URL уже есть параметр { $name }. Сначала удалите его оттуда.
settings-mcp-need-key = Добавьте хотя бы один заголовок или параметр URL.
settings-mcp-need-key-values = Введите значение для каждого ключа.

# Страница, которую браузер показывает после входа. Первая строка — код языка этого файла, например ru.
settings-mcp-page-lang = ru
settings-mcp-page-signed-in = Вход выполнен
settings-mcp-page-signed-in-detail = Можете закрыть эту вкладку и вернуться в Sheprd.
settings-mcp-page-declined = Вход отклонён
settings-mcp-page-declined-detail = Ничего не подключено. Чтобы попробовать снова, войдите из Sheprd.
settings-mcp-page-failed = Вход не завершился
settings-mcp-page-failed-detail = Если вы вошли в другой вкладке, Sheprd использует её. Иначе попробуйте снова из Sheprd.
settings-mcp-page-expired = Срок этого входа истёк
settings-mcp-page-expired-detail = Начните новый вход из Sheprd.
settings-mcp-page-no-token = Сервер не предоставил Sheprd доступ.
settings-mcp-page-other-server = На этот вход ответил другой сервер.
settings-mcp-page-open = Открыть Sheprd

settings-indicators-still = Индикаторы не движутся
settings-indicators-still-system = Система просит уменьшить анимацию, поэтому работающие индикаторы и свет у края окна неподвижны.
settings-indicators-still-always = Энергосбережение включено навсегда: работающие индикаторы и свет у края окна неподвижны. Укажите still_motion = "auto" или "never" в разделе [power] конфигурации, чтобы вернуть движение.
settings-indicators-still-low-power = Включён режим энергосбережения, поэтому работающие индикаторы и свет у края окна неподвижны. Выйдите из «Экономии энергии» или «Режима низкого энергопотребления» либо укажите still_motion = "never" в разделе [power] конфигурации, чтобы вернуть движение.
settings-indicators-still-battery = При работе от батареи работающие индикаторы и свет у края окна неподвижны ради экономии. Подключите питание или укажите still_motion = "never" в разделе [power] конфигурации, чтобы вернуть движение.
settings-chat-agents-update-all = Обновить CLI
settings-chat-agents-updating-all = Обновление…
settings-chat-agent-update = Обновить
settings-chat-agent-updating = Обновление…
settings-chat-agent-updated = Обновлено ({ $version })
settings-chat-agent-updated-plain = Обновлено
settings-chat-agent-up-to-date = Актуально ({ $version })
settings-chat-agent-up-to-date-plain = Актуально
settings-chat-agent-update-not-installed = Не установлено на этом хосте.
settings-chat-agent-update-pinned = Закреплено на { $version } в mise ({ $tool }).
settings-chat-agent-update-unresolved-mise = Управляется mise; не удалось проверить закреплённую версию.
settings-chat-agent-update-manual-only = Управляется { $method }; нажмите «Обновить», чтобы обновить вручную.
settings-chat-agent-update-unsupported = Автоматическое обновление недоступно.
settings-tabs-backend-sheprd = Sheprd
