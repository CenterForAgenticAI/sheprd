# Использование плана IBM Bob в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-ibmbob-setting-api-key = API-ключ IBM Bob с правом читать использование подписки, созданный на https://bob.ibm.com (тот же ключ, который Bob Shell использует как BOBSHELL_API_KEY).
usage-ibmbob-setting-token = Вместо API-ключа — bearer-токен IBM Cloud (JWT) для вашего аккаунта Bob. Он отправляется как "Authorization: Bearer <token>".

## Отчёт: Bobcoins, использованные по каждой команде относительно её
## бюджета. Bobcoins — это кредиты Bob; имена instance, команд и планов
## оставлены как их отправляет Bob.

usage-ibmbob-bobcoins-used = Использовано Bobcoins
usage-ibmbob-bobcoin-usage = Использование Bobcoins
# Использованные Bobcoins команды из её бюджета: $used и $limit — суммы как есть,
# например 10 и 40; $count — бюджет, для формы множественного числа.
usage-ibmbob-used-of = { $count ->
       *[other] { $used } / { $limit } Bobcoins
    }
# Использованные Bobcoins команды без бюджета; $count — использованная сумма.
usage-ibmbob-used = { $count ->
       *[other] использовано { $used } Bobcoins
    }
