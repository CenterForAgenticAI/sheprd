# Использование плана OpenCode Go в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-opencodego-setting-api-key = API-ключ OpenCode для аккаунта с подпиской Go, созданный на https://opencode.ai/auth в разделе API Keys. Предпочтительнее cookie. Если не задан, используется ключ, сохранённый `opencode auth login` в ~/.local/share/opencode/auth.json.
usage-opencodego-setting-cookie = Ваша сессия opencode.ai, используется когда API-ключ не задан. Войдите на https://opencode.ai/auth, откройте Developer Tools > Application > Cookies > https://opencode.ai и скопируйте cookie __Host-console_session и auth (подойдёт и любая из них одна). Вставьте их как "__Host-console_session=value; auth=value".
usage-opencodego-setting-workspace-id = Необязательно, для входа через cookie. Рабочее пространство для чтения: ID вида wrk_... или org_... либо его URL https://opencode.ai/console/.... По умолчанию используется первое рабочее пространство аккаунта.

## Отчёт: окна подписки Go и баланс Zen рабочего пространства. Go и
## OpenCode Go — названия продукта; Zen — шлюз моделей OpenCode.

usage-opencodego-zen-balance = Баланс Zen
usage-opencodego-subscription = Подписка
# У рабочего пространства нет подписки OpenCode Go.
usage-opencodego-none = Нет
