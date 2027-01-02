# Сбои GitHub: вход, запросы, GitHub CLI, поиск запросов на вытягивание и
# действия с ними. Слова самого GitHub и системы сохраняются как есть в
# $error и $reason.

error-github-authentication = Требуется аутентификация GitHub. Используйте меню > Вход в GitHub или задайте GH_TOKEN / GITHUB_TOKEN.
error-github-authorization = Авторизация GitHub не удалась. Проверьте настройки OAuth-приложения.
# HERDR_GITHUB_OAUTH_CLIENT_ID — переменная окружения.
error-github-client-id-encoding = HERDR_GITHUB_OAUTH_CLIENT_ID должен быть UTF-8
error-github-denied = Авторизация GitHub отклонена.
error-github-device = Неверный ответ авторизации устройства GitHub.
error-github-encoding = Неверная кодировка учётных данных GitHub.
error-github-expired = Код GitHub истёк. Войдите снова.
error-github-check-log-location = GitHub не сообщил, где находится журнал задания.
error-github-check-log-read = Журнал задания не удалось прочитать.
error-github-check-log-too-long = Журнал задания слишком длинный, чтобы прочитать его до конца.
error-github-forbidden = GitHub отклонил доступ: проверьте права токена или авторизацию SSO.
error-github-header = Неверный заголовок авторизации GitHub.
# $key — ключ конфига или переменная окружения, хранящая идентификатор клиента,
# например github.oauth_client_id.
error-github-invalid-client-id = { $key } должен содержать 1..256 ASCII-букв, цифр, '.', '_' или '-' (публичный идентификатор клиента, не секрет)
error-github-json = Неверный ответ GitHub в JSON.
# $error — собственное описание сбоя сетевой библиотекой.
error-github-network = Сетевой запрос GitHub не удался или истёк по времени ({ $error }).
error-github-query = Запрос GitHub не удался. Проверьте права токена на репозитории и лимиты.
error-github-rate-limit = Лимит GitHub исчерпан. Повторите позже.
# $time — местное время, часы и минуты, когда квота GitHub восстановится.
error-github-rate-limit-until = Лимит GitHub исчерпан. Повторите после { $time }.
error-github-read = Ответ GitHub не удалось прочитать в пределах размера/времени.
# $reason — текст самого GitHub.
error-github-rejected = GitHub отклонил запрос: { $reason }
# $repository — owner/name. $sign_in — как пользователь вошёл: app (GitHub App)
# или token (любой другой токен).
error-github-repository-hidden = { $sign_in ->
    [app] GitHub не видит { $repository } при этом входе. Вход через GitHub App достигает только репозиториев, на которые установлено приложение: установите его для владельца репозитория и одобрите запрашиваемые права, либо добавьте аккаунт, владеющий им, на странице GitHub.
   *[token] GitHub не видит { $repository } при этом входе. Проверьте удалённый репозиторий, доступ токена к репозиториям и авторизацию SSO, либо добавьте аккаунт, владеющий им, на странице GitHub.
}
error-github-size = Ответ GitHub превысил предел размера.
# $status — код состояния HTTP.
error-github-status = Запрос GitHub не удался (HTTP { $status }). Проверьте сеть и доступ к репозиторию.
error-github-token = Неверный токен GitHub. Замените настроенные учётные данные.
error-github-token-type = Неподдерживаемый тип токена GitHub.
# $kind — имя фоновой задачи, которая остановилась. $worker — её английское имя,
# показывается для задачи, не перечисленной здесь.
error-github-worker = { $kind ->
    [authentication] Рабочий процесс аутентификации GitHub остановился.
    [list] Рабочий процесс списка GitHub остановился.
    [profile] Рабочий процесс профиля GitHub остановился.
   *[other] Рабочий процесс GitHub { $worker } остановился.
}

## Списки аккаунтов [github] и enterprise. [github], accounts и enterprise — имена конфига.

error-github-accounts-duplicate-id = [github] accounts и enterprise содержат id { $id } дважды
error-github-accounts-id = [github] accounts id должен быть 32 шестнадцатеричными цифрами в нижнем регистре
error-github-accounts-not-a-list = [github] accounts должен быть списком таблиц аккаунтов
# $owner — имя как записано в конфиге, в кавычках.
error-github-accounts-owner = [github] accounts owner { $owner } не является именем пользователя или организации GitHub
error-github-accounts-random = Не удалось сгенерировать идентификатор аккаунта GitHub
# $server — хост как записан в конфиге, в кавычках.
error-github-accounts-server = [github] enterprise server { $server } не является именем хоста с необязательным портом
error-github-accounts-too-many = [github] accounts может содержать не более { $limit } аккаунтов

## GitHub CLI (gh). `gh auth login` и `gh auth status` — команды.

error-github-cli-host-keychain = GitHub CLI на этом устройстве хранит токен в связке ключей macOS, которую SSH-сессии не могут прочитать. Войдите здесь или выполните там `gh auth login --insecure-storage`.
error-github-cli-host-missing = GitHub CLI (gh) не найден на этом устройстве. Установите его там и выполните `gh auth login`, либо войдите здесь.
error-github-cli-host-timeout = GitHub CLI на этом устройстве не ответил в течение 20 секунд. Проверьте, что устройство доступно и там работает `gh auth status`, затем повторите.
error-github-cli-missing = GitHub CLI (gh) не найден. Установите его и выполните `gh auth login`, либо войдите здесь.
error-github-cli-process = Не удалось запустить GitHub CLI (gh).
error-github-cli-rejected = GitHub отклонил токен GitHub CLI. Выполните `gh auth login`, чтобы обновить его, затем повторите.
error-github-cli-signed-out = GitHub CLI не вошёл в github.com. Выполните `gh auth login`, затем повторите.
error-github-cli-timeout = GitHub CLI не ответил в течение 10 секунд. Проверьте `gh auth status`, затем повторите.

## Поиск запроса на вытягивание ветки.

error-github-pull-request-absolute-path = Демон не предоставил абсолютный чекаут и ключ репозитория.
error-github-pull-request-ambiguous = Несколько PR совпадают с этой веткой; PR не выбран.
error-github-pull-request-ambiguous-worktree = Несколько локальных рабочих деревьев совпадают с веткой демона.
error-github-pull-request-branch = Нет поддерживаемой ветки.
error-github-pull-request-branch-changed = Ветка чекаута изменилась. Ожидание метаданных демона.
error-github-pull-request-cancelled = Поиск PR отменён.
error-github-pull-request-checkout = Локальный чекаут недоступен или не является доверенным репозиторием Git.
error-github-pull-request-encoding = Неверный текст процесса.
error-github-pull-request-identity = Идентичность PR не совпадает с репозиторием и веткой.
error-github-pull-request-metadata = Нет метаданных репозитория.
error-github-pull-request-missing-worktree = Ни одно локальное рабочее дерево не совпадает с веткой демона.
error-github-pull-request-origin = Поиск PR поддерживает только GitHub.com и подписанные GitHub Enterprise Server источники.
# $kind — шаг, который сбился. $operation — его описание по-английски,
# показывается для шага, не перечисленного здесь.
error-github-pull-request-process = { $kind ->
    [configure-errors] Не удалось настроить ошибки процесса для поиска PR Git.
    [configure-output] Не удалось настроить вывод процесса для поиска PR Git.
    [create-channel] Не удалось создать канал вывода процесса для поиска PR Git.
    [launch-git] Не удалось запустить Git (установите git в PATH) для поиска PR Git.
    [read-output] Не удалось прочитать вывод процесса для поиска PR Git.
    [wait] Не удалось дождаться завершения процесса для поиска PR Git.
   *[other] Не удалось { $operation } для поиска PR Git.
}
error-github-pull-request-refreshing = Этот пул-реквест уже обновляется.
error-github-pull-request-repository = Репозиторий GitHub недоступен. Проверьте доступ к репозиторию и права токена.
error-github-pull-request-repository-mismatch = Локальный репозиторий не совпадает с метаданными демона.
error-github-pull-request-size = Ответ PR превысил предел размера.
error-github-pull-request-timeout = Поиск PR истёк по времени (15 секунд).
error-github-pull-request-untrusted-endpoint = Поиск PR требует ваш собственный локальный сокет сессии или сохранённое SSH-устройство. Другие расположения сокета не поддерживаются.
error-github-pull-request-workspace-repository = Папка рабочего пространства не находится в репозитории Git.
error-github-pull-request-worktree-lookup = Локальный репозиторий недоступен для поиска рабочих деревьев.

## Комментирование, слияние или чтение обзоров запроса на вытягивание.

error-github-pr-actions-busy = Действие с запросом на вытягивание уже выполняется.
error-github-pr-actions-comment-body = Введите комментарий не длиннее 4096 символов.
error-github-pr-actions-merge-changed = Ветка изменилась с момента открытия этого диалога. Проверьте запрос на вытягивание снова.
error-github-pr-actions-merge-method = Репозиторий не разрешает этот способ слияния.
error-github-pr-actions-process = Не удалось запустить рабочий процесс запроса на вытягивание.
error-github-pr-actions-target = С этим запросом на вытягивание нельзя работать здесь: он не открыт или его данные неполны. Обновите и повторите.
error-github-pr-actions-worker = Рабочий процесс запроса на вытягивание остановился. Проверьте запрос на вытягивание на GitHub перед повтором.

error-github-cli-account-mismatch = GitHub CLI выполнил вход под другим аккаунтом. Используйте `gh auth switch`, чтобы выбрать тот же аккаунт, что и в Sheprd.
error-github-pr-actions-app-merge-denied = У GitHub App нет прав на слияние этого pull request. Проверьте его доступ к репозиторию или слейте его на GitHub.
