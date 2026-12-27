# Настройки > Провайдеры: единый вход и настройка GitHub, GitLab,
# Azure DevOps и сервисов ревью.

settings-providers-tab-github = GitHub
settings-providers-tab-gitlab = GitLab
settings-providers-tab-azure = Azure DevOps
settings-providers-tab-reviews = Сервисы ревью

settings-providers-status-connected = Подключено
settings-providers-status-not-connected = Не подключено
settings-providers-status-checking = Проверка…
settings-providers-status-saving = Сохранение…
settings-providers-status-signing-in = Ожидание входа в браузере…
settings-providers-save = Сохранить
settings-providers-remove = Удалить
settings-providers-sign-out = Выйти
settings-providers-refresh = Обновить

## GitHub
settings-providers-github-section = Аккаунт GitHub
settings-providers-github-signed-in = Выполнен вход как { $login }
settings-providers-github-not-signed-in = Аккаунт GitHub не подключён.
settings-providers-github-accounts-extra = Настроено дополнительных аккаунтов или Enterprise: { $count }.
settings-providers-github-sign-in-browser = Войти в браузере
settings-providers-github-open-manager = Управлять всеми аккаунтами GitHub
settings-providers-github-open-device = Открыть GitHub
settings-providers-github-token-label = Персональный токен доступа
settings-providers-github-token-description = Вставьте персональный токен доступа GitHub с правом чтения repo, чтобы войти без OAuth в браузере.
settings-providers-github-token-placeholder = ghp_… или github_pat_…
settings-providers-github-token-save = Сохранить токен
settings-providers-github-env-notice = Используется токен из GH_TOKEN или GITHUB_TOKEN в окружении.
settings-providers-github-limits-section = Лимиты запросов API
settings-providers-github-limits-ok = Без ограничений
settings-providers-github-limits-blocked = Лимит исчерпан
settings-providers-github-limits-unknown = GitHub ещё не сообщил об использовании.
settings-providers-github-limits-points = Использовано единиц GraphQL: { $used } из { $limit } · осталось { $remaining }
settings-providers-github-limits-requests = Использовано запросов: { $used } из { $limit } · осталось { $remaining }
settings-providers-github-limits-reset = { $usage } · сброс в { $time }
settings-providers-github-limits-retry = GitHub отклоняет запросы этого аккаунта. Повтор через { $minutes } мин.
settings-providers-github-limits-updates = Проверка обновлений (без аккаунта)
settings-providers-github-limits-updates-blocked = GitHub отклоняет проверки обновлений из этой сети до сброса. На ваши аккаунты это не влияет.
settings-providers-github-limits-updates-note = Sheprd проверяет обновления без входа в аккаунт. GitHub считает эти запросы по публичному IP-адресу, общему для всей вашей сети.
settings-providers-github-unused-title = Неиспользуемые входы
settings-providers-github-unused-note = Не использовались в запросах не менее часа: { $names }. При выходе сохранённые данные входа удаляются с этого компьютера, а их репозитории читаются через основной аккаунт.
settings-providers-github-unused-place = @{ $login } ({ $place })
settings-providers-github-unused-sign-out = Выйти из неиспользуемых ({ $count })
settings-providers-github-unused-confirm = Подтвердить выход ({ $count })
settings-providers-github-unused-cancel = Отмена

## GitLab
settings-providers-gitlab-section = Инстансы GitLab
settings-providers-gitlab-empty = Инстансы GitLab ещё не сохранены. Добавьте gitlab.com или self-managed хост ниже либо войдите через OAuth.
settings-providers-gitlab-open-oauth = Войти через GitLab OAuth
settings-providers-gitlab-host-label = Хост GitLab
settings-providers-gitlab-host-placeholder = gitlab.com
settings-providers-gitlab-token-label = Персональный токен доступа
settings-providers-gitlab-token-description = Нужна область read_api для merge request'ов и задач. Хранится в системной связке ключей или в приватном файле учётных данных.
settings-providers-gitlab-token-placeholder = glpat-…
settings-providers-gitlab-saved = Токен GitLab для { $host } сохранён.
settings-providers-gitlab-removed = Вход GitLab для { $host } удалён.
settings-providers-gitlab-kind-oauth = OAuth
settings-providers-gitlab-kind-token = Токен

## Azure DevOps
settings-providers-azure-section = Организации Azure DevOps
settings-providers-azure-empty = Организации Azure DevOps ещё не сохранены. Добавьте имя организации и персональный токен доступа ниже.
settings-providers-azure-org-label = Организация
settings-providers-azure-org-placeholder = my-organization
settings-providers-azure-token-label = Персональный токен доступа
settings-providers-azure-token-description = Хранится в системной связке ключей или в приватном файле учётных данных. AZURE_DEVOPS_EXT_PAT переопределяет сохранённые токены.
settings-providers-azure-token-placeholder = Вставьте Azure DevOps PAT
settings-providers-azure-saved = Токен Azure DevOps для { $org } сохранён.
settings-providers-azure-removed = Токен Azure DevOps для { $org } удалён.

## Сервисы ревью
settings-providers-reviews-search = Сервисы ревью: Greptile, self-hosted reviewer или любой совместимый сервер для замечаний по коду и безопасности.
settings-providers-reviews-list-section = Сервисы ревью
settings-providers-reviews-list-description = Замечания от всех включённых здесь сервисов показываются вместе в правой панели чата. В строках отмечается, какой сервис сообщил о каждом замечании.
settings-providers-reviews-kind-greptile = Greptile
settings-providers-reviews-kind-self-hosted = Собственный сервер
settings-providers-reviews-kind-custom = Пользовательский
settings-providers-reviews-off = Выкл.
settings-providers-reviews-add-greptile = Добавить Greptile
settings-providers-reviews-add-self-hosted = Добавить свой сервер
settings-providers-reviews-add-custom = Добавить пользовательский
settings-providers-reviews-build-own = Создать свой
settings-providers-reviews-build-own-copied = Скопирован промпт для агента: вставьте его в чат, чтобы создать сервис ревью с навыком sheprd-review-services.
settings-providers-reviews-build-own-prompt = Используйте навык sheprd-review-services, чтобы создать сервис ревью для Sheprd в новой папке, запустите его на 127.0.0.1 и выполняйте для него `sheprd review-service check`, пока не пройдут все уровни.
settings-providers-reviews-section = Вход в { $service }
settings-providers-reviews-signed-in = Выполнен вход ({ $source })
settings-providers-reviews-signed-in-as = Выполнен вход как { $identity } ({ $source })
settings-providers-reviews-not-signed-in = Войдите через OAuth или вставьте API-ключ, чтобы загружать замечания ревью и безопасности { $service } в правую панель ACP-чата.
settings-providers-reviews-source-env = GREPTILE_API_KEY
settings-providers-reviews-source-api-key = API-ключ
settings-providers-reviews-source-oauth = OAuth
settings-providers-reviews-oauth-button = Войти через { $service }
settings-providers-reviews-oauth-cancel = Отменить вход
settings-providers-reviews-api-key-label = API-ключ
settings-providers-reviews-api-key-description = Хранится в системной связке ключей или в приватном файле учётных данных.
settings-providers-reviews-api-key-description-greptile = API-ключ уровня организации из app.greptile.com/api. Хранится в системной связке ключей или в приватном файле учётных данных.
settings-providers-reviews-api-key-placeholder = Вставьте API-ключ
settings-providers-reviews-api-key-save = Сохранить API-ключ
settings-providers-reviews-test = Проверить подключение
settings-providers-reviews-open-keys = Открыть API-ключи
settings-providers-reviews-settings-section = Параметры { $service }
settings-providers-reviews-no-credential-dir = Sheprd не удалось открыть свою приватную папку учётных данных.
settings-providers-reviews-name-label = Название
settings-providers-reviews-name-description = Показывается в настройках и на замечаниях, которые сообщает этот сервис.
settings-providers-reviews-api-url-label = URL API
settings-providers-reviews-api-url-description-greptile = Оставьте пустым для https://api.greptile.com или введите URL вашего self-hosted Greptile.
settings-providers-reviews-api-url-description = Базовый URL сервера. HTTPS или http:// на этом компьютере (localhost, 127.0.0.1). Проверить сервер можно командой `sheprd review-service check URL`.
settings-providers-reviews-tenant-label = Тенант организации
settings-providers-reviews-tenant-description = Необязательный handle или ID организации (X-Greptile-Tenant) для OAuth-аккаунтов с несколькими организациями.
settings-providers-reviews-tenant-placeholder = org-handle
settings-providers-reviews-security-label = Замечания безопасности
settings-providers-reviews-security-description = Показывать замечания по уязвимостям безопасности (P0, P1, P2) вместе с замечаниями ревью кода в правой панели ACP-чата.
settings-providers-reviews-orgs-label = Доступные организации
settings-providers-reviews-orgs-empty = Проверьте подключение или войдите, чтобы увидеть список организаций.
settings-providers-reviews-test-ok = Подключение к { $service } установлено (организаций: { $orgs }).
settings-providers-reviews-saved = Настройки { $service } сохранены.
settings-providers-reviews-key-saved = API-ключ { $service } сохранён.
settings-providers-reviews-signed-out = Выполнен выход из { $service }.
settings-providers-reviews-remove = Удалить
settings-providers-reviews-removed = { $service } удалён.
settings-providers-reviews-disabled = Сервисы ревью выключены в «Настройки > Лаборатория». Включите их, чтобы использовать здесь.
