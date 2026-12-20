/*
  AnalogInput

  Demonstrates analog input by reading an analog sensor on analog pin 0 and
  turning on and off a light emitting diode (LED) connected to digital pin 13.
*/

int sensorPin = A0;
int ledPin = 13;
int sensorValue = 0;

void setup() {
  pinMode(ledPin, OUTPUT);
}

void loop() {
  sensorValue = analogRead(sensorPin);
  digitalWrite(ledPin, HIGH);
  delay(sensorValue);
  digitalWrite(ledPin, LOW);
  delay(sensorValue);
}