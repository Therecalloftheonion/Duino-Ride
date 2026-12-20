/*
  BlinkWithoutDelay

  Turns on and off a light emitting diode (LED) connected to a digital pin,
  without using the delay() function.
*/

// constants won't change. Used here to set a pin number:
const int ledPin = LED_BUILTIN;

// Variables will change:
int ledState = LOW;             // ledState used to set the LED
unsigned long previousMillis = 0;  // will store last time LED was updated

// constants won't change:
const long interval = 1000;     // interval at which to blink (milliseconds)

void setup() {
  pinMode(ledPin, OUTPUT);
}

void loop() {
  unsigned long currentMillis = millis();

  if (currentMillis - previousMillis >= interval) {
    previousMillis = currentMillis;
    if (ledState == LOW) {
      ledState = HIGH;
    } else {
      ledState = LOW;
    }
    digitalWrite(ledPin, ledState);
  }
}