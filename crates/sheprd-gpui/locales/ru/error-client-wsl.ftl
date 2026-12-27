# Сбои подключения или управления дистрибутивом WSL (Windows Subsystem for Linux).
# wsl.exe и wslpath — команды Windows. $path — файл или папка, брошенная
# на терминал WSL.

error-client-wsl-catalog = неподдерживаемая версия, размер или записи списка устройств WSL
error-client-wsl-catalog-schema = неверная схема списка устройств WSL
error-client-wsl-closed = WSL-мост закрыт; проверьте, что дистрибутив запускается и Herdr установлен в нём
# $status — как завершился wsl.exe, словами системы.
error-client-wsl-command = wsl.exe завершился неудачей ({ $status })
error-client-wsl-host-exists = этот дистрибутив WSL уже является устройством
error-client-wsl-host-missing = этот дистрибутив WSL не сохранённое устройство
error-client-wsl-invalid-distro = недопустимое имя дистрибутива WSL
error-client-wsl-path-invalid = { $path } не абсолютный путь Windows, который может отобразить дистрибутив WSL
error-client-wsl-path-limit = дистрибутив WSL принимает не более 256 брошенных путей за раз
error-client-wsl-path-response = неверный ответ wslpath
error-client-wsl-path-unmapped = { $path } недоступен из этого дистрибутива WSL; доступны только его собственные файлы и смонтированные диски
error-client-wsl-timeout = WSL не ответил вовремя; дистрибутив может быть остановлен или ждать настройки
error-client-wsl-unsupported = дистрибутивы WSL доступны только на Windows
