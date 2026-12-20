/*
  Graph

  A simple example of communication from the Arduino board to the computer:
  the value of analog input 0 is sent out through the serial port and can be
  visualized with the Serial Plotter.
*/

void setup() {
  Serial.begin(9600);
}

void loop() {
  Serial.println(analogRead(A0));
  delay(2);
}