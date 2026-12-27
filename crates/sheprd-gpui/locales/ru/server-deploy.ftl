server-deploy-section = Развернуть сервер
server-deploy-lead = Поднимите мощный постоянный сервер DigitalOcean с полным Sheprd и собственным приватным relay меньше чем за 2 минуты — готовый к управлению с телефона или компьютера.

server-deploy-open-button = Развернуть сервер
server-deploy-remote-row = Развернуть полный сервер Sheprd
server-deploy-remote-row-note = Запускает мощный droplet DigitalOcean (до 60 vCPU / 256+ ГБ RAM) с Sheprd + приватным relay, готовый примерно за 2 минуты.

server-deploy-section-account = Аккаунт DigitalOcean
server-deploy-oauth-title = Войти через DigitalOcean
server-deploy-oauth-note = Подключите аккаунт DigitalOcean в один клик — API-токен не нужен.
server-deploy-oauth-signed-in = Выполнен вход в DigitalOcean (OAuth).
server-deploy-oauth-button = Войти через DigitalOcean
server-deploy-oauth-signing-in = Ожидание браузера…
server-deploy-oauth-sign-out = Выйти
server-deploy-oauth-token-toggle-show = Или использовать API-токен
server-deploy-oauth-token-toggle-hide = Скрыть API-токен
server-deploy-token-label = API-токен
server-deploy-token-placeholder = dop_v1_…
server-deploy-token-saved = Сохранено безопасно в системной связке ключей.
server-deploy-token-needed = Вставьте Personal Access Token DigitalOcean с правами Read & Write (безопасно сохраняется на этом компьютере).
server-deploy-token-get = Получить токен
server-deploy-token-save = Сохранить и загрузить
server-deploy-token-loading = Загрузка…
server-deploy-token-forget = Забыть
server-deploy-token-refresh = Обновить
server-deploy-error-save-credentials = Не удалось сохранить учётные данные DigitalOcean: { $error }
server-deploy-error-save-token = Не удалось сохранить токен DigitalOcean: { $error }

server-deploy-section-spec = Мощность и регион сервера
server-deploy-presets-label = Быстрые пресеты
server-deploy-presets-note = Выберите мощный пресет или любой размер вплоть до самых больших droplet DigitalOcean.
server-deploy-all-sizes-toggle-show = Показать все размеры ({ $count })
server-deploy-all-sizes-toggle-hide = Скрыть все размеры
server-deploy-selected-size = Выбрано: { $detail }
server-deploy-selected-size-fallback = Выбрано для { $region }: { $detail } (ближайшее совпадение для { $requested })
server-deploy-region-label = Регион
server-deploy-region-note = Выберите дата-центр ближе к месту, где вы работаете или летите.

server-deploy-section-options = Параметры
server-deploy-name-label = Имя сервера
server-deploy-name-placeholder = sheprd-nyc3-1a2b
server-deploy-domain-label = Свой домен (необязательно)
server-deploy-domain-placeholder = box.example.org
server-deploy-domain-note = Оставьте пустым для мгновенного автоматического HTTPS на IP-WITH-DASHES.sslip.io (DNS не нужен).
server-deploy-agents-label = Предустановить агентов для кода
server-deploy-agents-note = Устанавливаются в фоне после запуска Sheprd + relay, чтобы вы могли подключиться примерно за 2 минуты.
server-deploy-add-relay-label = Также добавить relay этого сервера в Sheprd
server-deploy-add-relay-note = Позволяет вашему компьютеру и сопряжённым телефонам маршрутизировать трафик через выделенный QUIC + WebSocket relay этого droplet.

server-deploy-cta = Развернуть сервер Sheprd
server-deploy-cta-deploying = Развёртывание…
server-deploy-cancel = Отмена

server-deploy-step-creating = Создание droplet DigitalOcean…
server-deploy-step-waiting-ip = Ожидание публичного IP для droplet { $name }…
server-deploy-step-booting = Установка Sheprd + relay на { $ip }…
server-deploy-step-waiting-server = Relay запущен — ожидание завершения запуска Sheprd…
server-deploy-step-finishing = Подключение компьютера и сохранение приватного relay…
server-deploy-elapsed = прошло { $seconds } с

server-deploy-ready-title = Сервер запущен и готов!
server-deploy-ready-note = { $name } ({ $ip }) сохранён в ваших устройствах, его приватный relay ({ $relay }) активен. Сопряжённые телефоны увидят его автоматически.
server-deploy-ready-no-desktop = { $name } ({ $ip }) работает с relay { $relay }. Добавьте его по SSH или сопрягите с телефона.

server-deploy-section-active = Запущенные серверы Sheprd
server-deploy-active-empty = На этом аккаунте DigitalOcean не найдено запущенных droplet серверов Sheprd.
server-deploy-destroy = Уничтожить
server-deploy-destroy-confirm = Подтвердить удаление
server-deploy-destroy-cancel = Оставить
server-deploy-destroying = Удаление…

server-deploy-add-device = Развернуть сервер
