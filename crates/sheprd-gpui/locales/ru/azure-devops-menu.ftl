# Страница меню аккаунта Azure DevOps: каждая организация, которую читает Orchestrator, токен, которым она читается, и вставка токена. $organization — имя организации Azure DevOps, например contoso; $user — имя, которое Azure DevOps показывает для аккаунта. AZURE_DEVOPS_EXT_PAT — переменная окружения, `az` — команда: оба остаются как есть.

azure-devops-menu-help = Вставьте персональный токен доступа, чтобы читать pull request и рабочие элементы. Ему нужны области Code (Read) и Work Items (Read).
azure-devops-menu-no-store = Это окно не хранит токены Azure DevOps.
azure-devops-menu-organization = Организация
azure-devops-menu-token = Персональный токен доступа
azure-devops-menu-create-token = Создать токен в Azure DevOps
azure-devops-menu-check-and-save = Проверить и сохранить
azure-devops-menu-forget = Забыть
azure-devops-menu-organization-first = Сначала введите имя организации.
azure-devops-menu-paste-first = Сначала вставьте токен.

# Откуда берётся токен организации, показывается как $from в строках ниже.
azure-devops-menu-from-environment = из AZURE_DEVOPS_EXT_PAT
azure-devops-menu-from-saved = сохранён здесь
azure-devops-menu-from-cli = из Azure CLI (az)

# Показывается как $projects в строках ниже.
azure-devops-menu-projects =
    { $count ->
        [one] { $count } проект
        [few] { $count } проекта
       *[other] { $count } проектов
    }
# Проектов больше, чем читает страница: $count — нижняя граница.
azure-devops-menu-projects-more = { $count }+ проектов
azure-devops-menu-projects-hidden = токен не перечисляет проекты

azure-devops-menu-looking = Поиск токена…
azure-devops-menu-no-token = Токена нет. Вставьте один ниже.
azure-devops-menu-checking = Проверка токена { $from }…
azure-devops-menu-signed-in = Вход выполнен, { $from }; { $projects }.
azure-devops-menu-refused = Azure DevOps отклонил токен { $from }. Вставьте новый.
azure-devops-menu-environment-refused = Azure DevOps отклонил AZURE_DEVOPS_EXT_PAT. Измените или сбросьте его: он пробуется перед токеном, сохранённым здесь.
azure-devops-menu-failed = { $error } Токен — { $from }.
azure-devops-menu-record-failed = { $error } Сохранение токена заменяет их.
azure-devops-menu-saved = Сохранено для { $organization }, вход как { $user }; { $projects }.
azure-devops-menu-removed = Токен для { $organization } забыт.

# Баннер раздела «Pull requests», пока репозиторий Azure DevOps ждёт токен; нажатие открывает эту страницу.
azure-devops-menu-connect-banner = Подключите Azure DevOps, чтобы читать { $repository }
