# Страницы «Стоимость» и «Токены» раздела «Использование»: токены, которые
# агенты использовали за период, прочитанные из их файлов сессий, и сколько бы
# это стоило по ценам API. $range — 24h, 7d, 30d или 90d как есть.

usage-activity-all-machines = Все машины
usage-activity-updating = Обновление…
usage-activity-loading = Чтение использования токенов…
usage-activity-error = Не удалось прочитать использование токенов: { $error }
usage-activity-empty = За этот период использования токенов пока нет. Sheprd читает его из файлов сессий Claude Code, Codex, Pi и omp на этом компьютере и на машинах, к которым он подключается.
usage-activity-cost = Оценочная стоимость
usage-activity-processed = Обработано токенов
# Под итоговым значением.
usage-activity-across = В { $sessions ->
        [one] { $sessions } сессии
        [few] { $sessions } сессиях
        [many] { $sessions } сессиях
       *[other] { $sessions } сессиях
    } · на { $machines ->
        [one] { $machines } машине
        [few] { $machines } машинах
        [many] { $machines } машинах
       *[other] { $machines } машинах
    }
# Изменение относительно предыдущего периода. $direction — up или down; $percent — целое число.
usage-activity-change = { $direction ->
        [up] ▲
       *[down] ▼
    } { $percent }% к предыдущему периоду { $range }
usage-activity-no-previous = В предыдущем периоде { $range } ничего нет
# Заголовок графика. $bucket — hour или day; $metric — cost или tokens.
usage-activity-chart = { $bucket ->
        [hour] { $metric ->
            [cost] Стоимость по часам
           *[tokens] Обработанные токены по часам
        }
       *[day] { $metric ->
            [cost] Стоимость по дням
           *[tokens] Обработанные токены по дням
        }
    }
usage-activity-providers = Провайдеры
# Под агентом: его доля от общего, затем другая мера ($other — стоимость или "N токенов").
usage-activity-share = { $percent } от { $metric ->
        [cost] стоимости
       *[tokens] токенов
    } · { $other }
usage-activity-share-tokens = { $tokens } токенов
usage-activity-unpriced-value = без цены
usage-activity-totals = Итого
# $bucket — hour или day.
usage-activity-per-active = { $tokens } за активный { $bucket ->
        [hour] час
       *[day] день
    }
usage-activity-savings = Экономия за счёт кэша
# Сколько сэкономили чтения из кэша, кратно тому, что было оплачено.
usage-activity-savings-times = { $times }× от оценочной стоимости
usage-activity-cached = Вход из кэша
usage-activity-cached-share = { $percent } от входа
usage-activity-uncached = Вход без кэша
usage-activity-written = { $tokens } записано в кэш
usage-activity-output = Выход
usage-activity-reasoning = в т. ч. рассуждения: { $tokens }
usage-activity-unpriced = Без цены
usage-activity-unpriced-note = токенов — модели без известной цены
usage-activity-cost-section = Стоимость
usage-activity-by-type = По типу
usage-activity-type-input = Вход
usage-activity-type-cache-read = Чтение из кэша
usage-activity-type-cache-write = Запись в кэш
usage-activity-type-output = Выход
usage-activity-by-speed = По скорости
usage-activity-speed-standard = Стандартная
usage-activity-speed-fast = Быстрая
usage-activity-fast-premium = надбавка за fast: { $cost }
usage-activity-models = По моделям
usage-activity-machines = По машинам
usage-activity-projects = По проектам
usage-activity-sessions = Самые затратные сессии
usage-activity-untitled = Сессия без названия
usage-activity-no-project = Без папки
usage-activity-note = Стоимость оценена по ценам API из модели и типов токенов каждого ответа; тарифные планы считают иначе.
