<p align="center">
  <img src="images/banner.png" alt="Fan speed: скорость кулеров на панели задач" width="100%">
</p>

<p align="center">
  <img src="https://img.shields.io/badge/BatteryHub-дополнение-58d6be" alt="BatteryHub">
  <img src="https://img.shields.io/badge/Windows-10%20%7C%2011-0078d4" alt="Windows 10 и 11">
  <img src="https://img.shields.io/badge/Python-3-3776ab" alt="Python 3">
  <img src="https://img.shields.io/badge/license-MIT-green" alt="MIT">
</p>

<p align="center">
  Показывает обороты кулеров процессора и видеокарты в <a href="https://github.com/ferloom/Wireless-Device-Battery-Monitor">BatteryHub</a>.<br>
  <a href="#возможности">Возможности</a> • <a href="#установка">Установка</a> • <a href="#настройки">Настройки</a> • <a href="#если-что-то-не-так">Помощь</a> • <a href="#english">English</a>
</p>

## Возможности

- **Обороты на панели задач.** Кольцо заполняется по мере разгона. Числа можно выключить и оставить только значки.
- **График при наведении.** Текущее значение, среднее и максимум за 1, 5 или 15 минут.
- **Цветные предупреждения.** Жёлтый в карточке, красный в карточке и на панели.
- **Сигнал об остановке.** Если кулер процессора или корпуса крутился и встал, значок мигает с "!".
- **23 языка** BatteryHub. Переводы, кроме русского и английского, машинные.

![Карточка в трёх состояниях](images/cards.png)

![Значки на панели](images/icons.png)

<sub>Картинки нарисованы из кода дополнения для примера, это не снимки экрана. В BatteryHub шрифт и фон могут немного отличаться.</sub>

## Установка

Сначала нужны:

1. [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor) с поддержкой дополнений.
2. [Python 3](https://www.python.org/downloads/).
3. [Libre Hardware Monitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases): запустить **от имени администратора** и включить **Options → Remote Web Server → Run**.

Потом в BatteryHub: **Дополнения → Неофициальные**, вставить ссылку и нажать **"Добавить ссылку"**:

```
https://github.com/MavicKei/BatteryHub-FanSpeed
```

## Настройки

| Настройка | Что делает |
|---|---|
| Показывать числа | Числа рядом со значками или только кольца |
| Обновлять каждые | 1, 2 или 5 секунд |
| Полное кольцо при | Какие обороты считать за 100% |
| Цветные предупреждения | Включить или выключить цвета |
| Жёлтый от / Красный от | Пороги в процентах |
| Датчик кулера ЦП | Автоматически или конкретный кулер |
| Длина графика | 1, 5 или 15 минут |
| Сигнал, если встал кулер | Мигающий значок при остановке |

## Если что-то не так

- **Прочерк вместо числа.** Проверьте, что Libre Hardware Monitor запущен и веб-сервер включён: `http://localhost:8085` должен открываться.
- **Только проценты у видеокарты.** Это данные `nvidia-smi`: без Libre Hardware Monitor обороты недоступны.
- **0 об у видеокарты.** Многие видеокарты сами останавливают кулеры, пока не нагреются.
- **Сигнал срабатывает зря.** Некоторые компьютеры нарочно останавливают кулеры корпуса: выключите сигнал.
- **Кулер процессора выбран неверно.** Укажите его в настройке "Датчик кулера ЦП".

## Конфиденциальность

Дополнение читает датчики на вашем компьютере и ничего не отправляет в интернет.

## English

CPU and GPU fan speed on the taskbar for [BatteryHub](https://github.com/ferloom/Wireless-Device-Battery-Monitor), with a hover chart, colour warnings and a stopped-fan alert. It reads sensors on your PC and sends nothing to the internet. It speaks BatteryHub's 23 languages; all but English and Russian are machine translations.

### Install

1. Install BatteryHub with add-on support, and [Python 3](https://www.python.org/downloads/) (keep "Add python.exe to PATH" checked).
2. Start [Libre Hardware Monitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases) **as administrator** and turn on **Options → Remote Web Server → Run**.
3. In BatteryHub open **Add-ons → Unofficial**, paste the link and press **Add link**:

```
https://github.com/MavicKei/BatteryHub-FanSpeed
```

### Troubleshooting

- **A dash instead of a number.** Check that Libre Hardware Monitor runs and that `http://localhost:8085` opens. After starting it, wait up to half a minute.
- **The graphics card shows percent only.** That comes from `nvidia-smi`; turns per minute need Libre Hardware Monitor.
- **The graphics card shows 0.** Many cards stop their fans until they warm up.
- **False stop alerts.** Some PCs stop case fans on purpose: turn the alert off.
- **Wrong CPU fan.** Choose it in the setting "CPU fan sensor".
- **The add-on does not start.** Check that `python --version` works in a new command prompt. The log is in `%LOCALAPPDATA%\BatteryHub\Addons\.logs`.

## Лицензия

[MIT](LICENSE)
