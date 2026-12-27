# Список ближайших устройств под полем SSH-цели в «Добавить устройство».

devices-discover-heading = Ближайшие устройства
devices-discover-waiting = Ждём, пока macOS разрешит Sheprd доступ к локальной сети…
# $sources перечисляет, где идёт поиск, например "SSH config, Tailscale, and
# Bonjour".
devices-discover-searching = Поиск: { $sources }…
devices-discover-found = { $count ->
        [0] Поиск завершён. Устройства не найдены.
        [one] Поиск завершён. Найдено { $count } устройство.
        [few] Поиск завершён. Найдено { $count } устройства.
       *[other] Поиск завершён. Найдено { $count } устройств.
    }
devices-discover-again = Искать снова
# Где найден хост: пользовательский ~/.ssh/config. Tailscale и Bonjour
# сохраняют свои имена.
devices-discover-ssh-config = Конфигурация SSH
# Почему источник ничего не нашёл. $source — одно из имён выше.
devices-discover-failed = { $source }: { $error }
# Списки источников, построенные по правилам CLDR: два имени, затем начало и
# конец длинного списка.
devices-discover-list-two = { $first } и { $second }
devices-discover-list-middle = { $start }, { $next }
devices-discover-list-end = { $start } и { $last }
