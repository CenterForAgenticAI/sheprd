# Использование плана Neuralwatt в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-neuralwatt-setting-api-key = API-ключ Neuralwatt, созданный или скопированный на https://portal.neuralwatt.com/dashboard.
usage-neuralwatt-setting-base-url = Необязательно. HTTPS URL API для прокси. По умолчанию https://api.neuralwatt.com.

## Отчёт: энергетический лимит подписки, лимит расходов ключа, предоплаченные
## кредиты и расход за этот месяц. Названия планов, период лимита ($period,
## например Monthly) и метод учёта оставлены как их отправляет Neuralwatt.

# Окно для подписки с годовой оплатой.
usage-neuralwatt-yearly = За год
usage-neuralwatt-energy = Энергия
# $used и $included — киловатт-часы, например 13.90 и 20.
usage-neuralwatt-energy-used = { $used } / { $included } кВт·ч
# Лимит расходов ключа по его периоду.
usage-neuralwatt-key-period = Ключ { $period }
usage-neuralwatt-key-allowance = Лимит ключа
usage-neuralwatt-this-month = В этом месяце
# Расход за этот месяц: $cost — сумма, например $4.20; $requests — количество
# запросов, например 1,234, а $count — то же число числом.
usage-neuralwatt-month-requests = { $count ->
        [one] { $cost } · { $requests } запрос
       [few] { $cost } · { $requests } запроса
       *[other] { $cost } · { $requests } запросов
    }
usage-neuralwatt-credits-used = Использовано кредитов
# $used и $total — суммы, например $17.32 и $50.00.
usage-neuralwatt-credits-of = { $used } из { $total }
# Строка плана; $plan — название плана, например Standard.
usage-neuralwatt-plan = План { $plan }
usage-neuralwatt-prepaid-credits = Предоплаченные кредиты
