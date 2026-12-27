# Страница «Машины» раздела «Использование»: CPU и память каждого устройства
# за последние от 24 часов до 90 дней и то, не пора ли его заменить.
# «Пиковая нагрузка» — уровень, ниже которого держалось получасовое окно,
# кроме самых кратких всплесков.

usage-machines-layout-table = Таблица
usage-machines-layout-lines = Линии
usage-machines-layout-heatmap = Тепловая карта
# Переключатель диапазона: последние 24 часа, 7 дней, 30 дней и 90 дней.
usage-machines-range-day = 24 ч
usage-machines-range-week = 7 д
usage-machines-range-month = 30 д
usage-machines-range-quarter = 90 д
# Что покрывает один столбец, точка или ячейка. $unit — minutes, hours или days.
usage-machines-step = { $unit ->
        [minutes] Шаг: { $count } мин · пиковая нагрузка
        [hours] { $count ->
            [1] Шаг: час · пиковая нагрузка
           *[other] Шаг: { $count } ч · пиковая нагрузка
        }
       *[days] { $count ->
            [1] Шаг: день · пиковая нагрузка
           *[other] Шаг: { $count } дн. · пиковая нагрузка
        }
    }
usage-machines-cpu = CPU
usage-machines-memory = Память
# Короткие подписи перед полосами CPU и памяти на тепловой карте.
usage-machines-cpu-short = CPU
usage-machines-memory-short = ПАМ
# Левый край оси времени; правый край — «сейчас».
usage-machines-axis-start = { $range ->
        [day] 24 часа назад
        [week] 7 дней назад
        [month] 30 дней назад
       *[quarter] 90 дней назад
    }

# Оценка состояния устройства.
usage-machines-verdict-collecting = Сбор данных
usage-machines-verdict-headroom = Есть запас
usage-machines-verdict-tight = Становится тесно
usage-machines-verdict-upgrade = Пора обновлять
# Причина. $metric — cpu или memory.
usage-machines-reason-collecting = { $days ->
        [0] Данных пока нет
        [1] Пока записан один день
        [one] Пока записан { $days } день
        [few] Пока записано { $days } дня
       *[other] Пока записано { $days } дней
    }
usage-machines-reason-full = { $metric ->
        [memory] Память на 90% и выше { $days } из { $of } дн.
       *[cpu] CPU на 90% и выше { $days } из { $of } дн.
    }
usage-machines-reason-filling = { $metric ->
        [memory] { $months ->
            [1] При таком темпе память заполнится примерно через месяц
           *[other] При таком темпе память заполнится примерно через { $months } мес.
        }
       *[cpu] { $months ->
            [1] При таком темпе CPU заполнится примерно через месяц
           *[other] При таком темпе CPU заполнится примерно через { $months } мес.
        }
    }
usage-machines-reason-steady = { $metric ->
        [memory] Память загружена, но не растёт
       *[cpu] CPU загружен, но не растёт
    }
usage-machines-reason-room = Запаса достаточно

# Легенда цветов тепловой карты.
usage-machines-legend-low = Ниже 65%
usage-machines-legend-mid = 65–85%
usage-machines-legend-high = Выше 85%
usage-machines-legend-none = Нет данных
usage-machines-empty = Пока ни для одного устройства нет записей CPU и памяти. Sheprd записывает их во время работы.
usage-machines-off = Запись выключена (record_capacity = false). Панель показывает то, что уже сохранено.
