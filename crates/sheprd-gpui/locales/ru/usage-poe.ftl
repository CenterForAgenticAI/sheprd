# Использование плана Poe в панели использования.

## Настройка: где взять каждое значение, которое читает провайдер. Имена
## настроек, переменные окружения, URL, имена cookie и заголовков, а также
## собственные пути меню сервиса оставлены как есть.

usage-poe-setting-api-key = API-ключ Poe, созданный или скопированный на https://poe.com/api/keys.

## Отчёт: баланс поинтов и история поинтов за последние 30 дней.
## Имена моделей (ботов) оставлены как их отправляет Poe.

usage-poe-points = Поинты
usage-poe-current-balance = Текущий баланс
usage-poe-today = Сегодня
usage-poe-last-7-days = Последние 7 дней
usage-poe-last-30-days = Последние 30 дней
usage-poe-top-model = Самая используемая модель
usage-poe-points-by-model = Поинты по моделям за последние 30 дней
# Количество поинтов; $points — число, а $amount — то же число в отображаемом виде,
# например 1,500 или 42.5.
usage-poe-point-count = { $points ->
        [one] { $amount } поинт
        [few] { $amount } поинта
       *[other] { $amount } поинтов
    }
# Расход за период; $points — usage-poe-point-count, $requests — количество
# запросов, а $count — оно же с разделителями, например 1,204.
usage-poe-summary = { $points } · { $requests ->
        [one] { $count } запрос
        [few] { $count } запроса
       *[other] { $count } запросов
    }
# То же, с $cost — стоимость периода в долларах, например $0.09.
usage-poe-summary-cost = { $points } · { $requests ->
        [one] { $count } запрос
        [few] { $count } запроса
       *[other] { $count } запросов
    } · { $cost }
# Модель, которая потратила больше всего; $model — её имя, $points —
# usage-poe-point-count.
usage-poe-model-points = { $model } · { $points }
