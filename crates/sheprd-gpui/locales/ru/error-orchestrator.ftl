# Оркестратор: записи задач и pull request'ов, их база данных и агенты,
# которых он запускает. Текст базы данных, Git, GitLab и системы остаётся
# как есть в $error.

# $id — прочитанный текст в кавычках. bd — программа Beads.
error-orchestrator-bead-id = ID bead { $id } не подходит для bd
error-orchestrator-beads-missing = Beads не установлен на этом хосте (bd не найден)
# $id — ID задачи Beads. $holder — кто её удерживает, как это называет bd.
error-orchestrator-bead-held = { $id } уже занята: { $holder }
# $id — ID задачи Beads.
error-orchestrator-bead-held-unknown = { $id } уже занята
error-orchestrator-busy = Уже выполняется несколько действий; попробуйте снова, когда одно из них завершится
error-orchestrator-cancelled = Отменено
# $error — собственное описание ошибки от базы данных.
error-orchestrator-database = Ошибка базы данных оркестратора: { $error }
# $kind — шаг, который завершился ошибкой. $operation — его описание на английском,
# показывается для шага, не перечисленного здесь.
error-orchestrator-failed = { $kind ->
    [claim-bead] Не удалось забрать bead: { $error }
    [create-worktree] Не удалось создать рабочее дерево: { $error }
    [delete-bead] Не удалось удалить bead: { $error }
    [discover-agents] Не удалось обнаружить установленных агентов: { $error }
    [name-pane] Не удалось назвать панель агента: { $error }
    [name-tab] Не удалось назвать вкладку агента: { $error }
    [open-repository] Не удалось открыть репозиторий: { $error }
    [read-base-commit] Не удалось прочитать базовый коммит: { $error }
    [read-bd-options] Не удалось прочитать параметры bd: { $error }
    [read-beads] Не удалось прочитать Beads: { $error }
    [read-beads-blockers] Не удалось прочитать блокировки Beads: { $error }
    [read-branches] Не удалось прочитать ветки: { $error }
    [read-checks] Не удалось прочитать проверки pull request: { $error }
    [read-github] Не удалось прочитать GitHub: { $error }
    [read-repository] Не удалось прочитать репозиторий: { $error }
    [read-workspaces] Не удалось прочитать рабочие пространства: { $error }
    [release-bead] Не удалось освободить bead: { $error }
    [remove-worktree] Не удалось удалить рабочее дерево: { $error }
    [resolve-beads-folder] Не удалось определить папку Beads: { $error }
    [send-message] Не удалось отправить сообщение: { $error }
    [send-prompt] Не удалось отправить промпт: { $error }
    [start-dolt] Не удалось запустить Dolt: { $error }
    [start-agent] Не удалось запустить агента: { $error }
    [stop-agent] Не удалось остановить агента: { $error }
   *[other] Не удалось выполнить { $operation }: { $error }
}
error-orchestrator-host-cannot-take = Этот хост не может принять этот репозиторий
error-orchestrator-host-not-shown = Покажите хост этого репозитория, чтобы отправить задачу в другое место
error-orchestrator-invalid-checkout = Сохранённая вкладка Orchestrator указывает на папку, которая не является абсолютным путём
# $key — прочитанный текст в кавычках.
error-orchestrator-item-key = Это не ключ элемента: { $key }
# $column — имя столбца базы данных.
error-orchestrator-json = Сохранённое значение { $column } не является корректным JSON: { $error }
error-orchestrator-menu-open = Сначала закройте открытое меню
# $found и $known — номера версий схемы базы данных.
error-orchestrator-newer-schema = Общие данные имеют схему { $found }; этот sheprd понимает до { $known }. Только чтение, пока не обновится.
error-orchestrator-no-data-directory = Нет каталога состояния для данных оркестратора
error-orchestrator-not-a-repository = Эта папка не находится внутри Git-репозитория
# $run — ID запуска.
error-orchestrator-not-owner = Запуск { $run } принадлежит другому приложению
error-orchestrator-not-web-address = Здесь открываются только веб-адреса
error-orchestrator-nothing-to-open = У этого запуска нет рабочего пространства Herdr для отображения
# Отправленный агент запустился, но отклонил свою модель; $detail — собственная строка агента.
error-orchestrator-model-refused = { $agent } запустился, но отклонил свою модель по умолчанию: { $detail } Выберите модель в диалоге отправки или переключите модель в панели агента.
error-orchestrator-model-refused-named = { $agent } запустился, но отклонил модель { $model }: { $detail } Выберите другую в диалоге отправки или переключите модель в панели агента.
# Отправленный агент так и не принял свой промпт, даже после повторной отправки.
error-orchestrator-prompt-not-taken = { $agent } запустился, но не принял свой промпт даже после повторной отправки; он ждёт в своей панели. Откройте её и отправьте задачу там.
error-orchestrator-retained = Рабочая копия, данные агента и возможная блокировка Beads сохранены для проверки: { $error }
error-orchestrator-action-lock = Не удалось получить блокировку действий репозитория: { $error }
error-orchestrator-ownership-uncertain = Не удалось подтвердить идентичность агента этого запуска. Его рабочая копия и терминал сохранены для проверки.
# $kind — шаг, который завершился ошибкой. $operation — его описание на английском,
# показывается для шага, не перечисленного здесь.
error-orchestrator-output = { $kind ->
    [claim-bead] При захвате bead получен неожиданный вывод
    [create-worktree] При создании рабочего дерева получен неожиданный вывод
    [delete-bead] При удалении bead получен неожиданный вывод
    [discover-agents] При поиске установленных агентов получен неожиданный вывод
    [name-pane] При именовании панели агента получен неожиданный вывод
    [name-tab] При именовании вкладки агента получен неожиданный вывод
    [open-repository] При открытии репозитория получен неожиданный вывод
    [read-base-commit] При чтении базового коммита получен неожиданный вывод
    [read-bd-options] При чтении параметров bd получен неожиданный вывод
    [read-beads] При чтении Beads получен неожиданный вывод
    [read-beads-blockers] При чтении блокировок Beads получен неожиданный вывод
    [read-branches] При чтении веток получен неожиданный вывод
    [read-checks] При чтении проверок pull request получен неожиданный вывод
    [read-github] При чтении GitHub получен неожиданный вывод
    [read-repository] При чтении репозитория получен неожиданный вывод
    [read-workspaces] При чтении рабочих пространств получен неожиданный вывод
    [release-bead] При освобождении bead получен неожиданный вывод
    [remove-worktree] При удалении рабочего дерева получен неожиданный вывод
    [resolve-beads-folder] При определении папки Beads получен неожиданный вывод
    [send-message] При отправке сообщения получен неожиданный вывод
    [send-prompt] При отправке промпта получен неожиданный вывод
    [start-agent] При запуске агента получен неожиданный вывод
    [stop-agent] При остановке агента получен неожиданный вывод
   *[other] { $operation } вернул неожиданный вывод
}
# $kind — шаг, который завершился ошибкой. $operation — его описание на английском,
# показывается для шага, не перечисленного здесь. $error — слова парсера JSON.
error-orchestrator-output-json = { $kind ->
    [claim-bead] При захвате bead получен некорректный JSON: { $error }
    [create-worktree] При создании рабочего дерева получен некорректный JSON: { $error }
    [delete-bead] При удалении bead получен некорректный JSON: { $error }
    [discover-agents] При поиске установленных агентов получен некорректный JSON: { $error }
    [name-pane] При именовании панели агента получен некорректный JSON: { $error }
    [name-tab] При именовании вкладки агента получен некорректный JSON: { $error }
    [open-repository] При открытии репозитория получен некорректный JSON: { $error }
    [read-base-commit] При чтении базового коммита получен некорректный JSON: { $error }
    [read-bd-options] При чтении параметров bd получен некорректный JSON: { $error }
    [read-beads] При чтении Beads получен некорректный JSON: { $error }
    [read-beads-blockers] При чтении блокировок Beads получен некорректный JSON: { $error }
    [read-branches] При чтении веток получен некорректный JSON: { $error }
    [read-checks] При чтении проверок pull request получен некорректный JSON: { $error }
    [read-github] При чтении GitHub получен некорректный JSON: { $error }
    [read-repository] При чтении репозитория получен некорректный JSON: { $error }
    [read-workspaces] При чтении рабочих пространств получен некорректный JSON: { $error }
    [release-bead] При освобождении bead получен некорректный JSON: { $error }
    [remove-worktree] При удалении рабочего дерева получен некорректный JSON: { $error }
    [resolve-beads-folder] При определении папки Beads получен некорректный JSON: { $error }
    [send-message] При отправке сообщения получен некорректный JSON: { $error }
    [send-prompt] При отправке промпта получен некорректный JSON: { $error }
    [start-agent] При запуске агента получен некорректный JSON: { $error }
    [stop-agent] При остановке агента получен некорректный JSON: { $error }
   *[other] { $operation } вернул некорректный JSON: { $error }
}
# $owner — прочитанный текст в кавычках.
error-orchestrator-owner = Неизвестный владелец запуска { $owner }
# $provider — прочитанный текст в кавычках.
error-orchestrator-provider = Неизвестный провайдер задач { $provider }
error-orchestrator-pull-request-changed = Запрос на слияние изменился после вашего подтверждения; посмотрите на него ещё раз перед слиянием
error-orchestrator-chat-elsewhere = Чат можно отправить только в Herdr на этой машине
# Приватный файл, из которого чат читает отправленную задачу.
error-orchestrator-chat-brief = Не удалось записать промпт чата: { $error }
error-orchestrator-chat-line = Команду чата нельзя ввести в оболочку; проверьте кавычки в значениях [chat.env]
# $url — адрес Git remote в кавычках.
error-orchestrator-remote-url = URL remote { $url } не указывает ни на один репозиторий
error-orchestrator-run-not-found = Запуск { $run } не найден
error-orchestrator-teleport = Не удалось настроить другой хост: { $error }
# $column — имя столбца базы данных; $value — сохранённый текст в кавычках.
error-orchestrator-time = Сохранённое значение { $column } не является корректным временем: { $value }
error-orchestrator-unsupported-host = Этот хост не может запускать скрипты оркестратора
error-orchestrator-worker = Не удалось запустить рабочий процесс оркестратора: { $error }
error-orchestrator-workspace-closed = Рабочее пространство этого запуска закрыто

## Файлы, которые оркестратор хранит как приватные для этого пользователя.

error-orchestrator-private-not-private = { $path } не является приватным файлом или каталогом, принадлежащим этому пользователю
error-orchestrator-private-prepare = Не удалось подготовить { $path }: { $error }

## Чтение задач и merge request'ов из GitLab. GITLAB_TOKEN — переменная
## окружения, .envrc — файл, read_api — область токена, а
## [gitlab] allow_plaintext_credentials — ключ конфигурации.

# $host — прочитанный текст в кавычках.
error-orchestrator-gitlab-address = Адрес GitLab для { $host } некорректен
error-orchestrator-gitlab-authentication = GitLab отклонил токен; замените его через кнопку аккаунта в правом верхнем углу
error-orchestrator-gitlab-code-expired = Срок действия кода входа GitLab истёк; подключитесь снова
error-orchestrator-gitlab-denied = Вход в GitLab был отклонён
error-orchestrator-gitlab-directory = Не удалось найти папку для сохранённых токенов GitLab: { $error }
error-orchestrator-gitlab-environment-refused = GitLab отклонил GITLAB_TOKEN; измените его или уберите, так как он проверяется раньше токена, сохранённого в приложении
error-orchestrator-gitlab-envrc-refused = GitLab отклонил GITLAB_TOKEN, заданный в .envrc этой рабочей копии; измените его там, так как он проверяется первым
# $repository — путь проекта GitLab, например group/project.
error-orchestrator-gitlab-forbidden = GitLab отказал в доступе к { $repository }; токену нужна область read_api
# $host — прочитанный текст в кавычках.
error-orchestrator-gitlab-host = { $host } не является именем хоста GitLab
error-orchestrator-gitlab-insecure-host = GitLab по адресу { $host } читается по обычному HTTP, а токен отправляется только по HTTPS: используйте remote https://
error-orchestrator-gitlab-insecure-remote = GitLab показывает { $repository } только после входа, а токен никогда не отправляется по обычному HTTP: используйте remote https://
error-orchestrator-gitlab-json = Ответ GitLab не является ожидаемым JSON: { $error }
# $origin — схема и хост, к которым обращались, например https://gitlab.com.
error-orchestrator-gitlab-network = Не удалось связаться с GitLab по адресу { $origin }: { $error }
error-orchestrator-gitlab-no-keyring = Нет работающей связки ключей рабочего стола для сохранения токена GitLab. Запустите GNOME Keyring, KWallet или KeePassXC, задайте [gitlab] allow_plaintext_credentials = true или используйте GITLAB_TOKEN
error-orchestrator-gitlab-no-store = Нет безопасного хранилища учётных данных для сохранения токена GitLab. Задайте [gitlab] allow_plaintext_credentials = true или используйте GITLAB_TOKEN
error-orchestrator-gitlab-not-found = GitLab не показывает проект { $repository } для этого токена
error-orchestrator-gitlab-rate-limit = Достигнут лимит запросов GitLab; чтение будет повторено позже
error-orchestrator-gitlab-read = Не удалось прочитать ответ GitLab: { $error }
error-orchestrator-gitlab-record = Сохранённые токены GitLab имеют неожиданный формат
error-orchestrator-gitlab-scope = GitLab отклонил доступ токена; ему нужна область read_api
error-orchestrator-gitlab-sign-in = GitLab показывает { $repository } только после входа: добавьте токен через кнопку аккаунта в правом верхнем углу
error-orchestrator-gitlab-size = Ответ GitLab превысил лимит размера
# $status — HTTP-код состояния.
error-orchestrator-gitlab-status = Запрос к GitLab завершился ошибкой (HTTP { $status })
error-orchestrator-gitlab-store = Не удалось прочитать или сохранить токен GitLab: { $error }
error-orchestrator-gitlab-token = Токен GitLab не подходит для передачи в HTTP-заголовке
error-orchestrator-gitlab-too-many-hosts = Токены GitLab сохраняются не более чем для { $limit } хостов
