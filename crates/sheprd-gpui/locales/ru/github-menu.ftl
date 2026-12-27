# Страница GitHub-входа в меню аккаунта: собственный аккаунт устройства,
# аккаунты сохранённых SSH-устройств и дополнительные аккаунты. Буква в
# скобках — клавиша, которая нажимает кнопку.

# $device — имя сохранённого устройства.
github-menu-host-own = Запросы на слияние на { $device } используют этот аккаунт.
# $login — логин GitHub.
github-menu-host-main = Запросы на слияние на { $device } используют ваш основной аккаунт @{ $login }. Войдите, чтобы использовать для этого устройства другой аккаунт.
github-menu-host-signed-out = Войдите, чтобы просматривать запросы на слияние на { $device }.
github-menu-host-reported = Запросы на слияние на { $device } читаются там, с аккаунтами, в которые выполнен вход на { $device }, и показываются здесь.
github-menu-connected-cli = Подключено через GitHub CLI
github-menu-connected = Подключено
github-menu-rate-limited = GitHub ограничил частоту запросов для @{ $login }. Повтор через { $minutes } мин.
github-menu-quota = Последнее сообщённое использование GraphQL: использовано { $used } из { $limit } единиц · осталось { $remaining }. Общий лимит с другими приложениями, использующими этот аккаунт.
github-menu-copy-code-step = 1. Скопируйте одноразовый код
github-menu-copied = Скопировано
github-menu-copy-code = Скопировать код
github-menu-paste-code-step = 2. Откройте GitHub и вставьте код
github-menu-checking = Проверка аккаунта GitHub...
github-menu-ready = Ваш аккаунт готов для поиска запросов на слияние.
github-menu-cli-available = GitHub CLI вошёл в аккаунт на этом компьютере. Используйте его сессию или войдите безопасно в браузере.
github-menu-host-cli-available = GitHub CLI вошёл в аккаунт на { $device }. Используйте этот аккаунт для pull request'ов на { $device } или войдите здесь.
github-menu-sign-in-note = Войдите безопасно в браузере, чтобы просматривать pull request'ы. GitHub CLI не требуется.
# $label — подпись первой ссылки подтверждения, например "Approve for @octocat".
github-menu-approve-key = { $label } (R)
github-menu-open = Открыть GitHub (O)
github-menu-use-cli = Использовать аутентификацию GitHub CLI (G)
github-menu-use-host-cli = Использовать GitHub CLI с { $device } (G)
github-menu-host-cli-login = Войти в GitHub CLI на { $device } (L)
github-menu-host-login-starting = Запуск входа в GitHub CLI на { $device }...
github-menu-host-login-code = Введите этот код на GitHub, чтобы войти в GitHub CLI на { $device }. Его вход сохраняется там в файле конфигурации, который Sheprd читает по SSH.
github-menu-host-login-verify = { $device } выбрал этот код. Подтверждайте его только если страница GitHub просит авторизовать GitHub CLI; если там указано другое приложение, отмените.
github-menu-host-login-failed = Вход в GitHub CLI на этом устройстве не завершился. Попробуйте снова или войдите здесь.
github-menu-try-again = Попробовать снова (S)
github-menu-use-another = Использовать другой аккаунт (S)
github-menu-sign-in-browser = Войти через браузер (S)
github-menu-sign-in = Войти (S)
github-menu-use-token = Использовать токен (T)
github-menu-add-account = Добавить аккаунт (A)
github-menu-save-token = Сохранить токен (Enter)
github-menu-cancel-token = Отмена (Esc)
github-menu-remove-account = Удалить аккаунт (D)
github-menu-stop-cli = Перестать использовать GitHub CLI (D)
github-menu-sign-out = Выйти (D)
github-menu-cli-no-repo-scope = У токена GitHub CLI нет области repo, поэтому приватные репозитории недоступны. Выполните `gh auth refresh --scopes repo`.
github-menu-cli-session = Для этой сессии приложения используется вход GitHub CLI. На этой платформе нет хранилища учётных данных, чтобы запомнить выбор.
github-menu-cli-keeps-token = GitHub CLI хранит этот токен; Sheprd ничего не сохраняет. После `gh auth logout` это приложение выйдет при следующей проверке.
github-menu-host-cli-keeps-token = GitHub CLI на { $device } хранит этот токен; Sheprd ничего не сохраняет и снова спрашивает { $device } по SSH. После `gh auth logout` там это приложение выйдет при следующей проверке.

# Дополнительные аккаунты.
github-menu-too-many-accounts = Можно добавить не более { $count } дополнительных аккаунтов и аккаунтов GitHub Enterprise.
github-menu-main-account = Основной аккаунт
github-menu-new-account = Новый аккаунт
github-menu-add-account-chip = + Добавить аккаунт (A)
github-menu-account-note = Войдите в аккаунт, который видит репозитории, недоступные вашему основному аккаунту, например Enterprise Managed User. Он читает репозитории, принадлежащие его логину и организациям; остальные остаются на основном аккаунте. Enterprise Managed User не может установить GitHub App Sheprd, поэтому для него используйте токен доступа (personal access token).
# $owners — владельцы GitHub, перечисленные через запятую.
github-menu-account-owners = Читает репозитории, принадлежащие { $owners }. Всё остальное использует ваш основной аккаунт. Добавьте владельцев в [github] accounts.
github-menu-token-label = Токен доступа (personal access token)
github-menu-token-help = Создайте его на github.com/settings/tokens от имени этого аккаунта: classic token с repo и read:org или fine-grained token с доступом на чтение Contents, Issues и Pull requests. Он будет проверен в GitHub, а затем сохранён как вход через браузер.

# Аккаунты GitHub Enterprise Server. GitHub Enterprise Server — название продукта.
github-menu-add-enterprise = Добавить аккаунт GitHub Enterprise (E)
github-menu-server-label = GitHub Enterprise Server
github-menu-server-placeholder = github.example.com
github-menu-server-help = Имя хоста сервера, с HTTPS-портом, если он не 443. Tab переводит к токену.
github-menu-server-invalid = Введите имя хоста, например github.example.com, с необязательным портом. Аккаунты GitHub.com добавляются через «Добавить аккаунт».
github-menu-add-enterprise-submit = Добавить аккаунт (Enter)
github-menu-enterprise-sign-in = Войдите с помощью токена доступа вашего аккаунта на этом сервере.
# $server — хост GitHub Enterprise Server.
github-menu-enterprise-note = Читает репозитории на { $server }. Репозитории там никогда не читаются аккаунтом GitHub.com.
# $server — хост GitHub Enterprise Server.
github-menu-enterprise-token-help = Создайте его на { $server } в настройках разработчика вашего аккаунта с доступом на чтение к репозиториям, issues и pull request'ам. Он будет проверен на { $server }, а затем сохранён как вход через браузер.

# Что GitHub App всё ещё требует от пользователя.
github-menu-install-title = Установите GitHub App
github-menu-install-body = GitHub App Sheprd не установлен для @{ $login } или какой-либо организации, поэтому загружаются только публичные репозитории. Установите его и выберите репозитории, которые ему можно читать.
github-menu-install-custom-body = GitHub App, указанный как oauth_client_id, не установлен для @{ $login } или какой-либо организации, поэтому загружаются только публичные репозитории. Установите его со страницы этого приложения на GitHub.
github-menu-install-link = Установить на GitHub
github-menu-approve-title = Подтвердите разрешения GitHub App
# $count — сколько владельцев должны подтвердить.
github-menu-approve-body = { $count ->
        [one] GitHub App Sheprd запрашивает новые разрешения. Пока они не подтверждены, приватные репозитории там не смогут показывать проверки, открывать pull request'ы, комментировать или выполнять слияние.
       *[other] GitHub App Sheprd запрашивает новые разрешения. Пока они не подтверждены, приватные репозитории там не смогут показывать проверки, открывать pull request'ы, комментировать или выполнять слияние.
    }
# $owner — собственный логин GitHub пользователя.
github-menu-approve-own = Подтвердить для @{ $owner }
# $owner — организация.
github-menu-approve-organization = Подтвердить для { $owner } (нужен владелец организации)
# Toast: $body — одно из сообщений выше.
github-menu-attention-toast = { $body } Откройте страницу GitHub через аватар в заголовке окна.
github-menu-more-owners = И ещё { $count } на GitHub.
github-menu-recheck-note = Sheprd скоро проверит снова после открытия этой страницы, и точка на аватаре исчезнет.
# Плейсхолдер поля токена: префиксы, с которых начинаются токены GitHub.
github-menu-token-placeholder = github_pat_… или ghp_…
