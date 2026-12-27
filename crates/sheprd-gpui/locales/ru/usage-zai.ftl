# Использование плана z.ai / GLM в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-zai-setting-api-key = API-ключ z.ai с https://z.ai/manage-apikey/apikey-list, а для BigModel China — с https://bigmodel.cn/usercenter/proj-mgmt/apikeys.
usage-zai-setting-region = "global" для api.z.ai (по умолчанию) или "bigmodel-cn" для open.bigmodel.cn, плана GLM Coding Plan в материковом Китае.
usage-zai-setting-api-host = HTTPS-хост, который заменяет хост API региона, например прокси.
usage-zai-setting-quota-url = Полный HTTPS URL, который заменяет endpoint квоты.
usage-zai-setting-balance-url = Полный HTTPS URL, который заменяет endpoint баланса BigModel China.
usage-zai-setting-usage-scope = "personal" (по умолчанию) или "team" для командного использования BigModel; для этого также нужны organization и project.
usage-zai-setting-organization = Для командного использования: откройте https://bigmodel.cn/coding-plan/team/usage-stats, выберите команду и в Developer Tools > Network скопируйте заголовок запроса Bigmodel-Organization из запроса quota/limit.
usage-zai-setting-project = Для командного использования: заголовок запроса Bigmodel-Project из того же запроса.

## Отчёт: токенные или кредитные квоты coding plan, лимит MCP и токены по
## моделям за последние 30 дней. Имена моделей и планов оставлены как их
## отправляет Z.ai, а MCP — название протокола.

# Окно квоты, которое Z.ai отправляет в часах; $hours — сколько их, например 3.
usage-zai-hours = { $hours } ч
# Окно квоты, длину которого Z.ai не указывает.
usage-zai-quota = Квота
usage-zai-quota-details = Подробности квоты
usage-zai-credit-quota = Кредитная квота
usage-zai-token-quota = Токенная квота
usage-zai-session-credit-quota = Кредитная квота сессии
usage-zai-session-token-quota = Токенная квота сессии
usage-zai-mcp-quota = Квота MCP
# Насколько использована квота; $percent — число, например 22.4, $limit и
# $remaining — количества, например 1000 и 776, а $counts говорит, какие из
# этих двух значений прислал Z.ai.
usage-zai-detail = использовано { $percent }%{ $counts ->
        [both] { " · " }лимит { $limit } · осталось { $remaining }
        [limit] { " · " }лимит { $limit }
        [remaining] { " · " }осталось { $remaining }
       *[none] {""}
    }
# Кредитные планы стоят вдвое дороже в пиковые часы, по будням 06:00–10:00 UTC.
usage-zai-quota-rate = Тариф квоты
usage-zai-peak = Пик
usage-zai-off-peak = Вне пика
usage-zai-account-balance = Баланс аккаунта
usage-zai-tokens-last-30-days = Токены за последние 30 дней
# Модель, для которой Z.ai сообщает токены без имени.
usage-zai-unknown-model = Неизвестно
