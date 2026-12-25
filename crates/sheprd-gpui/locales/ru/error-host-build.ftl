# Сбои копирования одной из вспомогательных программ этого приложения,
# например sheprd-automate или sheprd-remote-control, на хост.

# $program — имя вспомогательной программы; $path — сборка, которую поставляет это приложение.
error-host-build-binary = Не удалось прочитать сборку { $program } по адресу { $path }
error-host-build-checksum = Копия на хосте не совпала со сборкой этого приложения; ничего не установлено
# $output — что вывела команда `uname -sm`.
error-host-build-platform = Не удаётся определить платформу хоста по `uname -sm`: { $output }
