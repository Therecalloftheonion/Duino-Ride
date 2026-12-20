/*
  DigitalReadSerial

  Reads a digital input on pin 2, prints the result to the Serial Monitor.
  Connect a pushbutton or switch between pin 2 and 5V, with a 10k resistor
  from pin 2 to ground.
*/

int pushButton = 2;

void setup() {
  Serial.begin(9600);
  pinMode(pushButton, INPUT);
}

void loop() {
  int buttonState = digitalRead(pushButton);
  Serial.println(buttonState);
  delay(1);
}