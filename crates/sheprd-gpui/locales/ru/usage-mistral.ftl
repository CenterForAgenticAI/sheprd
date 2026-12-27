# Использование плана Mistral в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-mistral-setting-cookie = Войдите на https://admin.mistral.ai/organization/usage, откройте Developer Tools > Application > Cookies для https://admin.mistral.ai и скопируйте cookie ory_session_… (её имя заканчивается суффиксом конкретного проекта) и csrftoken. Вставьте их как "name=value; name2=value2"; также подойдёт заголовок Cookie любого запроса к admin.mistral.ai.

## Отчёт: расход API и токены за этот месяц, включённые в подписку лимиты
## API и Vibe, а также кредиты. Vibe — название продукта, имена моделей
## оставлены как их отправляет Mistral.

usage-mistral-api-spend = Расход API в этом месяце
usage-mistral-credits = Кредиты
# Окно и факт: расход API, включённый в подписку.
usage-mistral-included-api = Включённый API
# Расход лимита: $used и $limit — суммы, например 0.51 EUR и 25.50 EUR.
usage-mistral-allowance-used = использовано { $used } из { $limit }
usage-mistral-allowances = Лимиты
usage-mistral-tokens-this-month = Токены в этом месяце
usage-mistral-input = Вход
usage-mistral-output = Выход
usage-mistral-cached = Кэш
# Сколько моделей использовали токены в этом месяце.
usage-mistral-models = Модели
usage-mistral-spend-by-model = Расход по моделям
