# Терминалы, которые запускает herdr-core (Herdr 2), отрисовываются приложением во вкладках.

core-terminals-open-workspace = Сначала откройте рабочее пространство
# Приложение хранит рабочие пространства Herdr 2 только для этого компьютера.
core-terminals-workspaces-need-core = herdr-core не установлен на этом хосте, поэтому он не хранит рабочих пространств Herdr 2. Выберите «Установить Herdr 2» в меню хоста, чтобы добавить его
# Новая вкладка на SSH-хосте, облачной машине или WSL-дистрибутиве без
# herdr-core запускается в Herdr хоста.
core-terminals-host-without-core = herdr-core не установлен на этом хосте, поэтому вкладка запускается в его Herdr. Выберите «Установить Herdr 2» в меню хоста, чтобы добавить его
core-terminals-space-without-core = herdr-core не установлен на этом хосте, поэтому пространство открывается в его Herdr. Выберите «Установить Herdr 2» в меню хоста, чтобы добавить его
core-terminals-too-many-tabs = Открыто слишком много вкладок
# Изменение сохранённого рабочего пространства или вкладки Herdr 2, которое
# отклонила общая копия хоста, доступная каждому компьютеру и телефону,
# показывающему этот хост. $reason — ошибка, на английском или от herdr-core.
core-terminals-shared-refused = Другие клиенты хоста не увидят это изменение: { $reason }
# Новая вкладка или разделение в пространстве приложения Herdr для настольных
# систем, которым владеет то приложение, а Sheprd только показывает его.
core-terminals-herdr-app-read-only = Это пространство принадлежит приложению Herdr. Открывайте новые вкладки и разделения там или в рабочем пространстве Sheprd
# Переименование, зеркалирование или закрытие панели во вкладке приложения
# Herdr для настольных систем, которым оно владеет. Закрытие всей вкладки лишь
# скрывает её здесь.
core-terminals-herdr-app-owned = Эта вкладка принадлежит приложению Herdr, поэтому меняйте её там. Закрытие только скрывает её здесь
# Агент автоматизации работает в Herdr 2 этого компьютера, а не на показанном хосте.
core-terminals-this-computer = Этот агент работает на этом компьютере; покажите его, чтобы открыть агента
core-terminals-connecting = Подключение к herdr-core...
# $reason — ошибка, на английском или от herdr-core.
core-terminals-unavailable = herdr-core недоступен: { $reason }
core-terminals-start-failed = Не удалось запустить терминал: { $reason }
# herdr-core (Herdr 2) был обновлён или пересобран во время работы, поэтому не
# запускает новых терминалов до перезапуска. После каждого текста отдельной
# строкой идёт команда перезапуска, одинаковая на всех языках.
core-terminals-stale-title = Herdr 2 требует перезапуска
core-terminals-stale-body = Он был обновлён или пересобран во время работы и не может запускать новые терминалы. Выполните это на его компьютере и попробуйте снова; запущенные программы продолжат работу.
# $reason — почему не удался собственный перезапуск приложения, на английском или от herdr-core.
core-terminals-stale-restart-failed = Он был обновлён или пересобран во время работы, и Sheprd не смог перезапустить его: { $reason }. Выполните это и попробуйте снова; запущенные программы продолжат работу.
core-terminals-exited = Завершился с кодом { $code }
core-terminals-ended = Завершён
# Показывается поверх последнего кадра терминала, пока приложение переподключается к herdr-core.
core-terminals-reconnecting = Переподключение...
core-terminals-input-dropped = Нет подключения к herdr-core: ввод не отправлен
core-terminals-pane-own-tab = Другое окно разделило эту вкладку, пока она была на весь экран, поэтому её новая панель открылась в отдельной вкладке
# Что сообщает агент в разделённой панели рядом со своим заголовком.
core-terminals-state-blocked = заблокирован
core-terminals-state-done = готово
core-terminals-state-idle = простаивает
core-terminals-state-working = работает
core-terminals-mirror-needs-pane = Сначала щёлкните панель Herdr 2, которую нужно зеркалировать
# Строка меню панели, открывающая вид панели только для наблюдения в новой вкладке.
core-terminals-menu-mirror = Зеркалировать в новой вкладке
# «Переименовать панель» или «Переместить панель» для зеркала Herdr 2 только для наблюдения.
core-terminals-mirror-only-watches = Зеркало только наблюдает: переименуйте или переместите панель там, где в неё вводят
# «Переместить панель» для панели Herdr 2 или «Переместить в рабочее
# пространство» для вкладки, когда идти некуда.
core-terminals-nowhere-to-move = Нет другой вкладки или рабочего пространства, куда это переместить
# Показывается в виде терминала только для наблюдения, в который вводит другой вид.
core-terminals-watching = Наблюдение
core-terminals-edit-failed = Не удалось открыть историю в редакторе
# Редактирование scrollback сохраняет его на этом компьютере, поэтому для
# панели, работающей в Herdr 2 другой машины, это запрещено.
core-terminals-edit-remote = Редактирование scrollback работает только для панелей на этом компьютере
# Установка herdr-core (Herdr 2) на сохранённое устройство из его меню.
# $device — имя устройства; $version — версия herdr-core.
core-terminals-install-started = Установка Herdr 2 на { $device }...
core-terminals-install-installed = Herdr 2 (herdr-core { $version }) установлен на { $device }
core-terminals-install-present = На { $device } уже есть Herdr 2
core-terminals-install-running = Herdr 2 уже устанавливается на { $device }
# $reason объясняет причину, на английском или от устройства.
core-terminals-install-failed = Не удалось установить Herdr 2 на { $device }: { $reason }
core-terminals-install-local = этот компьютер использует herdr-core, поставляемый вместе с Sheprd
core-terminals-install-demo = herdr-core этого демо-хоста вымышлен, поэтому ничего не устанавливается
core-terminals-tmux-disabled = Эта сборка не включает поддержку tmux.
# Уведомление OSC 9 / 777 от программы внутри панели терминала. Всегда с
# префиксом, чтобы вывод терминала не мог выдать себя за сообщения интерфейса.
core-terminals-osc-notification = Терминал: { $message }
core-terminals-osc-notification-source = Терминал ({ $source }): { $message }
core-terminals-t3-imported = { $threads ->
        [one] Импортирован { $threads } тред
        [few] Импортировано { $threads } треда
       *[other] Импортировано { $threads } тредов
    } из T3 Code, в { $projects ->
        [one] { $projects } проекте
        [few] { $projects } проектах
       *[other] { $projects } проектах
    }
core-terminals-t3-failed = Не удалось подключиться к T3 Code
core-terminals-t3-failed-no-command = T3 Code запущен, но Sheprd не нашёл команду t3 для входа. Добавьте t3 в PATH и попробуйте снова.
core-terminals-t3-failed-detail = Вход через t3 auth pairing create не удался. Попробуйте снова или выполните её в терминале, чтобы увидеть причину.
core-terminals-t3-signed-out = T3 Code выполнил выход Sheprd
core-terminals-t3-signed-out-detail = Переподключитесь, чтобы снова показать его проекты и треды.
core-terminals-t3-retry = Повторить
core-terminals-t3-reconnect = Переподключиться
core-terminals-t3-connecting = Подключение…
core-terminals-t3-not-now = Не сейчас
core-terminals-t3-opening = Открываю { $title }…
core-terminals-t3-open-failed = Не удалось открыть тред T3 Code
core-terminals-t3-read-only = Это рабочее пространство — проект T3 Code. Начинайте треды в T3 Code или откройте рабочее пространство Sheprd
core-terminals-t3-owned = Эта вкладка следует за тредом T3 Code. Закрытие только скрывает её здесь
