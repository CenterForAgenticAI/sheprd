# Прослушиваемые порты в строке состояния: глобус и :3000 :5173 после него,
# каждый открывает свою страницу во вкладке браузера напрямую или через SSH-туннель.

# Как группу называет программа чтения с экрана.
listening-ports-label = Прослушиваемые порты
# Подсказка порта: что слушает, затем что делает нажатие, отдельной строкой.
# $process — имя программы; $address — например *:3000.
listening-ports-listening = { $process } слушает { $address }
listening-ports-unnamed-listening = Процесс слушает { $address }
# $url — адрес страницы.
listening-ports-open = Открыть { $url }
# $target — SSH-хост.
listening-ports-open-tunnel = Открыть через SSH-туннель к { $target }
listening-ports-unreachable = Недоступно с этого компьютера
# Кнопка закрытия туннеля.
listening-ports-close-tunnel = Закрыть SSH-туннель к { $target }:{ $port }
listening-ports-tunnel-closed = SSH-туннель к :{ $port } закрыт
listening-ports-tunnel-opening = Туннель к этому порту уже открывается
# $error — причина.
listening-ports-open-failed = Не удалось открыть :{ $port }: { $error }
