# Нагрузка устройства: показания CPU, памяти и GPU в строке состояния,
# индикаторы в строках хостов и всплывающая подсказка над ними.

# Короткие метки перед значениями; по длине примерно как исходные.
system-load-cpu = CPU
system-load-memory = ПАМ
system-load-gpu = GPU
system-load-video-memory = VRAM
system-load-disk = ДИСК
# $free — размер, например «42 GB».
system-load-disk-free = свободно { $free }
# Устройство так и не ответило.
system-load-unavailable = CPU и память недоступны
# Ожидание первого ответа устройства.
system-load-waiting = CPU и память…

# Первая строка подсказки называет устройство.
system-load-demo = Демонстрационный компьютер
system-load-this-machine = Этот компьютер
# $distro — имя дистрибутива WSL.
system-load-wsl = WSL · { $distro }
# $name — имя виртуальной машины Azure.
system-load-azure-vm = Виртуальная машина Azure · { $name }
system-load-azure-sandbox = Песочница Azure
# $percent — целое число; $cores равно 0, если устройство не сообщило количество.
system-load-tooltip-cpu =
    { $cores ->
        [0] CPU { $percent }%
        [one] CPU { $percent }% из { $cores } ядра
       *[other] CPU { $percent }% из { $cores } ядер
    }
# Первое измерение ещё выполняется.
system-load-tooltip-cpu-measuring =
    { $cores ->
        [0] CPU: измерение…
        [one] CPU: измерение… из { $cores } ядра
       *[other] CPU: измерение… из { $cores } ядер
    }
# Средняя нагрузка за 1, 5 и 15 минут.
system-load-tooltip-load = нагрузка { $one } { $five } { $fifteen }
# Две части одной строки подсказки.
system-load-tooltip-joined = { $first } · { $second }
# $used и $total — размеры, например «6.8 GB».
system-load-tooltip-memory = Память { $used } из { $total } ({ $percent }%)
system-load-tooltip-gpu =
    { $cards ->
        [1] GPU { $percent }%
       *[other] GPU { $percent }% по { $cards } картам
    }
# GPU сообщает объём памяти, но не загруженность.
system-load-tooltip-gpu-unmeasured =
    { $cards ->
        [1] GPU
       *[other] GPU по { $cards } картам
    }
system-load-tooltip-video-memory = Видеопамять { $used } из { $total } ({ $percent }%)
system-load-tooltip-disk = Диск: свободно { $free } из { $total } (занято { $percent }%)
# $uptime — время работы устройства, как его формируют system-load-uptime-*.
system-load-tooltip-up = Время работы { $uptime }

# Размеры в двоичных единицах, как в Activity Monitor и free -h.
system-load-gigabytes = { $size } ГБ
system-load-terabytes = { $size } ТБ
# Как долго устройство работает, в двух крупнейших единицах,
# достаточно коротко для колонки таблицы.
system-load-uptime-days = { $days } д { $hours } ч
system-load-uptime-hours = { $hours } ч { $minutes } мин
system-load-uptime-minutes = { $minutes } мин
