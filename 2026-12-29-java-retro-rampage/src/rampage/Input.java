package rampage;

/** What the player wants during one tick: forward and strafe from -1 to 1, turn in radians. */
record Input(double forward, double strafe, double turn, boolean fire) {
    static final Input NONE = new Input(0, 0, 0, false);
}
